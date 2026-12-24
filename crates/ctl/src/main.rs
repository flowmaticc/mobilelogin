// SPDX-License-Identifier: Apache-2.0
//! mobilelogin-ctl: emparejar, listar y revocar móviles, probar una autenticación y ver la auditoría.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use futures::{SinkExt, StreamExt};
use mobilelogin_proto::*;
use std::path::PathBuf;
use std::process::ExitCode;
use tokio::net::UnixStream;
use tokio_util::codec::{Framed, LinesCodec};

#[derive(Parser)]
#[command(about = "Administración de MobileLogin", version)]
struct Args {
    /// Socket de control del servicio.
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Genera un código de emparejamiento (QR) para un usuario.
    Pair {
        #[arg(long)]
        user: String,
        /// Dirección que debe usar el móvil para llegar al PC.
        #[arg(long)]
        addr: Option<String>,
        /// Imprime solo el contenido del QR en JSON.
        #[arg(long)]
        json: bool,
        /// Para la interfaz gráfica: JSON con el enlace, el QR en SVG y la huella TLS.
        #[arg(long)]
        gui: bool,
    },
    /// Lista los móviles emparejados.
    Devices {
        #[arg(long)]
        json: bool,
    },
    /// Revoca un móvil al instante.
    Revoke { device_id: String },
    /// Pide una aprobación al móvil, como lo hará el módulo PAM.
    Test {
        #[arg(long)]
        user: String,
        #[arg(long, default_value = "mobilelogin-test")]
        service: String,
        #[arg(long, default_value_t = 30)]
        timeout: u64,
        /// Origen que se enseña en el móvil (p. ej. una IP), como el que envía sshd.
        #[arg(long)]
        origin: Option<String>,
        /// Como «contraseña y móvil»: espera a que reconecte un móvil vinculado.
        #[arg(long)]
        require: bool,
    },
    /// Dibuja un QR con un texto (por ejemplo, el enlace de descarga de la app).
    /// No necesita el servicio.
    Qr {
        text: String,
        /// SVG en lugar de dibujarlo en la terminal.
        #[arg(long)]
        svg: bool,
    },
    /// Datos públicos de este equipo (identificador, huella TLS, puerto).
    Info {
        #[arg(long)]
        json: bool,
    },
    /// Red actual y redes de confianza (donde el PC atiende al móvil).
    Networks {
        #[arg(long)]
        json: bool,
    },
    /// Añade la red actual a las de confianza (root). Desde entonces el PC solo atiende al
    /// móvil en las redes de confianza.
    TrustNetwork {
        #[arg(long, default_value = "Red de casa")]
        label: String,
    },
    /// Quita una red de confianza (root). Sin ninguna, el móvil se atiende en cualquier red.
    UntrustNetwork { id: String },
    /// Muestra los últimos registros de auditoría.
    Audit {
        #[arg(long, default_value_t = 20)]
        limit: u32,
        #[arg(long)]
        json: bool,
    },
}

type Conn = Framed<UnixStream, LinesCodec>;

fn print_networks(r: CtlResponse, json: bool) -> Result<()> {
    match r {
        CtlResponse::Networks { current, trusted } => {
            if json {
                println!("{}", serde_json::json!({"current": current, "trusted": trusted}));
                return Ok(());
            }
            let ok = trusted.is_empty() || current.as_ref().is_some_and(|c| trusted.iter().any(|t| &t.id == c));
            println!("Red actual: {}", current.as_deref().unwrap_or("desconocida"));
            if trusted.is_empty() {
                println!("Sin redes de confianza: el móvil se atiende en cualquier red.");
            } else {
                println!("Redes de confianza:");
                for t in &trusted {
                    println!("  {}  {}", t.id, t.label);
                }
                println!("{}", if ok { "Ahora se atiende al móvil." } else { "Ahora NO se atiende al móvil (red no de confianza)." });
            }
            Ok(())
        }
        CtlResponse::Error { message } => bail!("{message}"),
        other => bail!("respuesta inesperada: {other:?}"),
    }
}

async fn request(conn: &mut Conn, req: &CtlRequest) -> Result<()> {
    conn.send(serde_json::to_string(req)?).await?;
    Ok(())
}

async fn response(conn: &mut Conn) -> Result<CtlResponse> {
    let line = conn.next().await.context("el servicio cerró la conexión")??;
    let r: CtlResponse = serde_json::from_str(&line)?;
    if let CtlResponse::Error { message } = &r {
        bail!("{message}");
    }
    Ok(r)
}

fn fecha(ts: i64) -> String {
    let d = now() - ts;
    if d < 60 {
        format!("hace {d} s")
    } else if d < 3600 {
        format!("hace {} min", d / 60)
    } else if d < 86_400 {
        format!("hace {} h", d / 3600)
    } else {
        format!("hace {} días", d / 86_400)
    }
}

async fn run(args: Args) -> Result<ExitCode> {
    if let Cmd::Qr { text, svg } = &args.cmd {
        let qr = qrcode::QrCode::new(text.as_bytes())?;
        if *svg {
            println!("{}", qr.render::<qrcode::render::svg::Color>().min_dimensions(320, 320).quiet_zone(true).build());
        } else {
            println!("{}", qr.render::<qrcode::render::unicode::Dense1x2>().quiet_zone(true).build());
        }
        return Ok(ExitCode::SUCCESS);
    }
    let sock = args.socket.unwrap_or_else(|| client_socket(unsafe { libc::getuid() }));
    let stream = UnixStream::connect(&sock)
        .await
        .with_context(|| format!("no se pudo conectar con el servicio en {}", sock.display()))?;
    let mut conn = Framed::new(stream, LinesCodec::new_with_max_length(MAX_LINE));

    match args.cmd {
        Cmd::Pair { user, addr, json, gui } => {
            request(&mut conn, &CtlRequest::PairStart { user, addr }).await?;
            if let CtlResponse::Pairing { payload, expires_in } = response(&mut conn).await? {
                let text = serde_json::to_string(&payload)?;
                if gui {
                    let uri = payload.to_uri();
                    let svg = qrcode::QrCode::new(uri.as_bytes())?
                        .render::<qrcode::render::svg::Color>()
                        .min_dimensions(320, 320)
                        .quiet_zone(true)
                        .build();
                    println!(
                        "{}",
                        serde_json::json!({
                            "uri": uri,
                            "svg": svg,
                            "tls_pin": payload.tls_pin,
                            "host_name": payload.host_name,
                            "expires_in": expires_in,
                        })
                    );
                } else if json {
                    println!("{text}");
                } else {
                    let uri = payload.to_uri();
                    let qr = qrcode::QrCode::new(uri.as_bytes())?;
                    println!("{}", qr.render::<qrcode::render::unicode::Dense1x2>().quiet_zone(true).build());
                    println!("Escanea este código con la cámara del móvil en los próximos {} minutos.", expires_in / 60);
                    println!("Huella TLS del PC: {}", payload.tls_pin);
                    println!("Enlace: {uri}");
                }
            }
        }
        Cmd::Devices { json } => {
            request(&mut conn, &CtlRequest::Devices).await?;
            if let CtlResponse::Devices { devices } = response(&mut conn).await? {
                if json {
                    println!("{}", serde_json::to_string(&devices)?);
                    return Ok(ExitCode::SUCCESS);
                }
                if devices.is_empty() {
                    println!("No hay móviles emparejados.");
                }
                for d in devices {
                    let estado = match d.revoked_at {
                        Some(t) => format!("REVOCADO {}", fecha(t)),
                        None => "activo".to_string(),
                    };
                    println!(
                        "{}  {:<20}  usuario {:<12}  {}  emparejado {}  atestación: {}",
                        d.id, d.name, d.user, estado, fecha(d.created_at), d.attestation
                    );
                }
            }
        }
        Cmd::Revoke { device_id } => {
            request(&mut conn, &CtlRequest::Revoke { device_id }).await?;
            if let CtlResponse::Revoked { device_id } = response(&mut conn).await? {
                println!("Dispositivo {device_id} revocado.");
            }
        }
        Cmd::Test { user, service, timeout, origin, require } => {
            request(&mut conn, &CtlRequest::Authenticate { user, service, timeout_s: timeout, origin, require }).await?;
            loop {
                match response(&mut conn).await? {
                    CtlResponse::Pending { code, devices, .. } => {
                        println!("Solicitud enviada a {devices} móvil(es). Código en pantalla: {code}");
                    }
                    CtlResponse::Result { outcome, detail } => {
                        println!("Resultado: {outcome:?} {detail}");
                        return Ok(if outcome == Outcome::Approved { ExitCode::SUCCESS } else { ExitCode::from(1) });
                    }
                    other => bail!("respuesta inesperada: {other:?}"),
                }
            }
        }
        Cmd::Qr { .. } => unreachable!("se atiende antes de conectar"),
        Cmd::Networks { json } => {
            request(&mut conn, &CtlRequest::Networks).await?;
            print_networks(response(&mut conn).await?, json)?;
        }
        Cmd::TrustNetwork { label } => {
            request(&mut conn, &CtlRequest::TrustNetwork { label }).await?;
            print_networks(response(&mut conn).await?, false)?;
        }
        Cmd::UntrustNetwork { id } => {
            request(&mut conn, &CtlRequest::UntrustNetwork { id }).await?;
            print_networks(response(&mut conn).await?, false)?;
        }
        Cmd::Info { json } => {
            request(&mut conn, &CtlRequest::Info).await?;
            if let CtlResponse::Info { host_id, host_name, tls_pin, port } = response(&mut conn).await? {
                if json {
                    println!(
                        "{}",
                        serde_json::json!({"host_id": host_id, "host_name": host_name, "tls_pin": tls_pin, "port": port})
                    );
                } else {
                    println!("Equipo: {host_name}\nIdentificador: {host_id}\nPuerto: {port}\nHuella TLS: {tls_pin}");
                }
            }
        }
        Cmd::Audit { limit, json } => {
            request(&mut conn, &CtlRequest::Audit { limit }).await?;
            if let CtlResponse::Audit { entries } = response(&mut conn).await? {
                if json {
                    println!("{}", serde_json::to_string(&entries)?);
                    return Ok(ExitCode::SUCCESS);
                }
                for e in entries.into_iter().rev() {
                    println!(
                        "{:>12}  {:<18} usuario={} disp={} sol={} {}",
                        fecha(e.ts),
                        e.event,
                        e.user.unwrap_or_default(),
                        e.device_id.unwrap_or_default(),
                        e.request_id.map(|r| r.chars().take(8).collect::<String>()).unwrap_or_default(),
                        e.detail.unwrap_or_default()
                    );
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Error: {e:#}");
            ExitCode::from(2)
        }
    }
}
