// SPDX-License-Identifier: Apache-2.0
//! Móvil simulado. Habla el mismo protocolo que hablará la app Android.
//!
//! Diferencia importante: aquí las claves privadas se guardan en un fichero y la
//! "huella" es pulsar Enter. En Android la clave de autorización vive en Keystore
//! y solo firma tras BiometricPrompt. Es una herramienta de pruebas, no un cliente real.

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use futures::{SinkExt, StreamExt};
use mobilelogin_proto::*;
use p256::ecdsa::SigningKey;
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::process::ExitCode;
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_rustls::{client::TlsStream, TlsConnector};
use tokio_util::codec::{Framed, LinesCodec};

/// Acepta solo el certificado cuya huella venía en el QR (no hay CA ni nombre DNS).
/// Es lo mismo que hará la app Android con un TrustManager propio.
#[derive(Debug)]
struct PinnedCert {
    pin: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedCert {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if cert_pin(end_entity.as_ref()) == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("el certificado del PC no coincide con el emparejado".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 no está permitido".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Parser)]
#[command(about = "Móvil simulado de MobileLogin (solo para pruebas)")]
struct Args {
    /// Fichero con la identidad del móvil simulado.
    #[arg(long, global = true)]
    state: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Auto {
    /// Pregunta en la terminal (Enter = huella correcta, n = rechazar).
    Ask,
    Approve,
    Deny,
    /// Rechaza y, además, avisa «No he sido yo».
    NotMe,
    /// No responde: sirve para probar la caducidad.
    Ignore,
}

#[derive(Subcommand)]
enum Cmd {
    /// Se empareja usando el contenido del QR.
    Pair {
        #[arg(long)]
        payload: String,
        #[arg(long, default_value = "Móvil simulado")]
        name: String,
    },
    /// Se conecta al PC y espera solicitudes.
    Listen {
        #[arg(long, value_enum, default_value = "ask")]
        auto: Auto,
        /// Guarda la decisión firmada para la prueba de repetición.
        #[arg(long)]
        capture: Option<PathBuf>,
        /// Termina tras la primera respuesta del PC.
        #[arg(long)]
        once: bool,
        /// Ataque de prueba: responde con la firma de una decisión capturada antes
        /// en lugar de firmar el desafío nuevo. El PC debe rechazarla.
        #[arg(long)]
        reuse_signature: Option<PathBuf>,
    },
    /// Reenvía una decisión capturada. Sale con 0 si el PC la rechaza (lo correcto).
    Replay {
        #[arg(long)]
        file: PathBuf,
    },
    /// Pide una acción en el PC (lock, logout, reboot, poweroff, unpair) y la firma.
    /// Sale con 0 si el PC la acepta.
    Action {
        #[arg(value_enum)]
        action: SimAction,
        /// Prueba de ataque: firma con la clave de conexión (sin huella). El PC debe rechazarla.
        #[arg(long)]
        conn_key: bool,
        /// Prueba de ataque: envía dos veces la misma firma. La segunda debe rechazarse.
        #[arg(long)]
        twice: bool,
    },
    /// Muestra la actividad de este móvil en el PC.
    Activity,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SimAction {
    Lock,
    Logout,
    Reboot,
    Poweroff,
    Unpair,
}

impl From<SimAction> for PcAction {
    fn from(a: SimAction) -> Self {
        match a {
            SimAction::Lock => PcAction::Lock,
            SimAction::Logout => PcAction::Logout,
            SimAction::Reboot => PcAction::Reboot,
            SimAction::Poweroff => PcAction::Poweroff,
            SimAction::Unpair => PcAction::Unpair,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SimState {
    device_id: String,
    user: String,
    host_id: String,
    host_name: String,
    addr: String,
    port: u16,
    tls_pin: String,
    /// Solo en el simulador: en Android esta clave no sale de Keystore.
    auth_sk: String,
    conn_sk: String,
}

type Conn = Framed<TlsStream<TcpStream>, LinesCodec>;

fn default_state() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/share/mobilelogin-sim/device.json")
}

fn key_from_hex(s: &str) -> Result<SigningKey> {
    SigningKey::from_slice(&hex::decode(s)?).map_err(|_| anyhow!("clave guardada no válida"))
}

fn load(path: &Path) -> Result<SimState> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("no hay móvil emparejado en {} (usa «pair»)", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

fn save(path: &Path, st: &SimState) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(st)?)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

async fn send(conn: &mut Conn, msg: &FromPhone) -> Result<()> {
    conn.send(serde_json::to_string(msg)?).await?;
    Ok(())
}

async fn recv(conn: &mut Conn) -> Result<ToPhone> {
    let line = conn.next().await.context("el PC cerró la conexión")??;
    Ok(serde_json::from_str(&line)?)
}

/// Conecta y devuelve (conexión, host_id, host_name, nonce del servidor).
async fn connect(addr: &str, port: u16, pin: &str) -> Result<(Conn, String, String, String)> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedCert { pin: pin.to_string(), provider }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![ALPN.to_vec()];

    let tcp = TcpStream::connect((addr, port)).await.with_context(|| format!("no se pudo conectar a {addr}:{port}"))?;
    let tls = TlsConnector::from(Arc::new(cfg))
        .connect(ServerName::try_from(TLS_SERVER_NAME)?, tcp)
        .await
        .context("conexión TLS rechazada")?;
    let mut conn = Framed::new(tls, LinesCodec::new_with_max_length(MAX_LINE));
    match recv(&mut conn).await? {
        ToPhone::ServerHello { v, host_id, host_name, nonce } => {
            if v != PROTOCOL_VERSION {
                bail!("versión de protocolo del PC no soportada: {v}");
            }
            Ok((conn, host_id, host_name, nonce))
        }
        other => bail!("saludo inesperado: {other:?}"),
    }
}

async fn login(st: &SimState) -> Result<Conn> {
    let (mut conn, host_id, _, nonce) = connect(&st.addr, st.port, &st.tls_pin).await?;
    if host_id != st.host_id {
        bail!("el equipo no es el emparejado (host_id distinto)");
    }
    let proof = sign(&key_from_hex(&st.conn_sk)?, &conn_message(&host_id, &nonce));
    send(&mut conn, &FromPhone::Login { device_id: st.device_id.clone(), proof, app_version_code: None, app_version_name: None }).await?;
    match recv(&mut conn).await? {
        ToPhone::LoggedIn { .. } => Ok(conn),
        ToPhone::Error { message } => bail!("el PC rechazó la conexión: {message}"),
        other => bail!("respuesta inesperada: {other:?}"),
    }
}

async fn pair(path: &Path, payload: &str, name: &str) -> Result<()> {
    let p = PairingPayload::parse(payload)?;
    let (mut conn, host_id, host_name, nonce) = connect(&p.addr, p.port, &p.tls_pin).await?;
    if host_id != p.host_id {
        bail!("el equipo que responde no es el del QR");
    }
    let auth_sk = random_signing_key();
    let conn_sk = random_signing_key();
    let auth_pub = public_key_b64(&auth_sk);
    let conn_pub = public_key_b64(&conn_sk);
    let msg = pair_message(&host_id, &nonce, &p.secret, &auth_pub, &conn_pub);
    send(
        &mut conn,
        &FromPhone::Pair {
            v: PROTOCOL_VERSION,
            secret: p.secret.clone(),
            device_name: name.to_string(),
            conn_proof: sign(&conn_sk, &msg),
            auth_proof: sign(&auth_sk, &msg),
            auth_pubkey: auth_pub,
            conn_pubkey: conn_pub,
            attestation: Some("software-simulador".into()),
            auth_attestation: None,
            conn_attestation: None,
        },
    )
    .await?;
    match recv(&mut conn).await? {
        ToPhone::Paired { device_id, user } => {
            save(
                path,
                &SimState {
                    device_id: device_id.clone(),
                    user: user.clone(),
                    host_id,
                    host_name: host_name.clone(),
                    addr: p.addr,
                    port: p.port,
                    tls_pin: p.tls_pin,
                    auth_sk: hex::encode(auth_sk.to_bytes()),
                    conn_sk: hex::encode(conn_sk.to_bytes()),
                },
            )?;
            println!("Emparejado con «{host_name}» como dispositivo {device_id} para el usuario {user}.");
            Ok(())
        }
        ToPhone::Error { message } => bail!("el PC rechazó el emparejamiento: {message}"),
        other => bail!("respuesta inesperada: {other:?}"),
    }
}

async fn ask() -> Result<Decision> {
    tokio::task::spawn_blocking(|| {
        print!("Toca el sensor: Enter = aprobar, n = rechazar > ");
        std::io::stdout().flush().ok();
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        Ok(if line.trim().eq_ignore_ascii_case("n") { Decision::Deny } else { Decision::Approve })
    })
    .await?
}

async fn listen(st: &SimState, auto: Auto, capture: Option<&Path>, once: bool, reuse: Option<&Path>) -> Result<bool> {
    let mut conn = login(st).await?;
    println!("Conectado a «{}». Esperando solicitudes…", st.host_name);
    loop {
        match recv(&mut conn).await? {
            ToPhone::AuthRequest { challenge, host_name, code, origin, .. } => {
                if challenge.host_id != st.host_id {
                    println!("Solicitud ignorada: viene de otro equipo.");
                    continue;
                }
                if challenge.display_code() != code {
                    println!("Solicitud ignorada: el código no corresponde al desafío.");
                    continue;
                }
                let quedan = challenge.expires_at - now();
                if let Some(o) = &origin {
                    println!("  Origen:   {o}");
                }
                println!(
                    "\nSolicitud de acceso\n  Equipo:   {host_name}\n  Usuario:  {}\n  Servicio: {}\n  Código:   {code}\n  Caduca en {quedan} s",
                    challenge.user, challenge.service
                );
                let decision = match auto {
                    Auto::Ask => ask().await?,
                    Auto::Approve => Decision::Approve,
                    Auto::Deny | Auto::NotMe => Decision::Deny,
                    Auto::Ignore => {
                        println!("(modo ignorar: sin respuesta)");
                        continue;
                    }
                };
                let signature = match reuse {
                    Some(path) => match serde_json::from_str(&std::fs::read_to_string(path)?)? {
                        FromPhone::Decision { signature, .. } => {
                            println!("(ataque de prueba: reutilizando una firma antigua)");
                            signature
                        }
                        _ => bail!("el fichero no contiene una decisión"),
                    },
                    None => sign(&key_from_hex(&st.auth_sk)?, &challenge.signed_message(decision)),
                };
                let msg = FromPhone::Decision { request_id: challenge.request_id.clone(), decision, signature };
                if let Some(path) = capture {
                    std::fs::write(path, serde_json::to_string(&msg)?)?;
                }
                println!("Decisión firmada: {decision:?}");
                send(&mut conn, &msg).await?;
                if matches!(auto, Auto::NotMe) {
                    send(&mut conn, &FromPhone::Report { request_id: challenge.request_id.clone() }).await?;
                    println!("Avisado: «No he sido yo»");
                }
            }
            ToPhone::DecisionResult { accepted, reason, .. } => {
                println!("Respuesta del PC: {} ({reason})", if accepted { "aceptada" } else { "rechazada" });
                if once {
                    return Ok(accepted);
                }
            }
            ToPhone::Error { message } => println!("Error del PC: {message}"),
            other => println!("Mensaje inesperado: {other:?}"),
        }
    }
}

async fn replay(st: &SimState, file: &Path) -> Result<bool> {
    let captured: FromPhone = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    let mut conn = login(st).await?;
    send(&mut conn, &captured).await?;
    loop {
        match recv(&mut conn).await? {
            ToPhone::DecisionResult { accepted, reason, .. } => {
                println!("Repetición {} por el PC: {reason}", if accepted { "ACEPTADA" } else { "rechazada" });
                return Ok(!accepted);
            }
            other => println!("Mensaje: {other:?}"),
        }
    }
}

async fn action(st: &SimState, a: SimAction, conn_key: bool, twice: bool) -> Result<bool> {
    let mut conn = login(st).await?;
    send(&mut conn, &FromPhone::ActionRequest { action: a.into() }).await?;
    let ch = loop {
        match recv(&mut conn).await? {
            ToPhone::ActionChallenge { challenge } => break challenge,
            ToPhone::ActionResult { message, .. } => {
                println!("Acción rechazada al pedirla: {message}");
                return Ok(false);
            }
            _ => {}
        }
    };
    let key = key_from_hex(if conn_key { &st.conn_sk } else { &st.auth_sk })?;
    let signature = sign(&key, &ch.signed_message());
    let mut ok = true;
    for _ in 0..if twice { 2 } else { 1 } {
        let msg = FromPhone::ActionConfirm { action_id: ch.action_id.clone(), signature: signature.clone() };
        send(&mut conn, &msg).await?;
        loop {
            if let ToPhone::ActionResult { ok: r, message, .. } = recv(&mut conn).await? {
                println!("Acción {}: {message}", if r { "ACEPTADA" } else { "rechazada" });
                ok = r;
                break;
            }
        }
    }
    Ok(ok)
}

async fn activity(st: &SimState) -> Result<bool> {
    let mut conn = login(st).await?;
    send(&mut conn, &FromPhone::GetActivity).await?;
    loop {
        if let ToPhone::Activity { entries } = recv(&mut conn).await? {
            for e in entries {
                println!("{} {} {}", e.ts, e.event, e.detail.unwrap_or_default());
            }
            return Ok(true);
        }
    }
}

async fn run(args: Args) -> Result<bool> {
    let path = args.state.unwrap_or_else(default_state);
    match args.cmd {
        Cmd::Pair { payload, name } => pair(&path, &payload, &name).await.map(|_| true),
        Cmd::Listen { auto, capture, once, reuse_signature } => {
            listen(&load(&path)?, auto, capture.as_deref(), once, reuse_signature.as_deref()).await
        }
        Cmd::Replay { file } => replay(&load(&path)?, &file).await,
        Cmd::Action { action: a, conn_key, twice } => action(&load(&path)?, a, conn_key, twice).await,
        Cmd::Activity => activity(&load(&path)?).await,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("Error: {e:#}");
            ExitCode::from(2)
        }
    }
}
