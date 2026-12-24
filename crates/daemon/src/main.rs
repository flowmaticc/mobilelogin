// SPDX-License-Identifier: Apache-2.0
//! mobilelogind: crea desafíos, los envía a los móviles emparejados y verifica sus firmas.
//!
//! Dos interfaces:
//! - TLS 1.3 sobre TCP para los móviles (JSON por líneas). El PC usa un certificado propio
//!   cuya huella va en el QR: el móvil solo habla con ese PC. El canal protege la
//!   privacidad; la autorización sigue dependiendo de la firma biométrica.
//! - Socket Unix de control para `mobilelogin-ctl` y el módulo PAM.

mod attest;
mod db;

use anyhow::{anyhow, bail, ensure, Context, Result};
use clap::Parser;
use futures::{Sink, SinkExt, Stream, StreamExt};
use mobilelogin_proto::*;
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};
use tokio_rustls::TlsAcceptor;
use tokio_util::codec::{Framed, LinesCodec, LinesCodecError};

#[derive(Parser)]
#[command(about = "Servicio de autenticación de MobileLogin")]
struct Args {
    /// Fichero SQLite (dispositivos, solicitudes, auditoría).
    #[arg(long)]
    db: PathBuf,
    /// Dirección donde escuchan los móviles.
    #[arg(long, default_value = "127.0.0.1:47200")]
    listen: SocketAddr,
    /// Socket de control (por defecto según el usuario que ejecuta el servicio).
    #[arg(long)]
    socket: Option<PathBuf>,
    /// Nombre del equipo que verá el móvil.
    #[arg(long)]
    host_name: Option<String>,
    /// Dirección que se pone en el QR para que el móvil llegue al PC. Por defecto se
    /// detecta la IP de la red local en el momento de emparejar.
    #[arg(long)]
    advertise: Option<String>,
    /// SOLO PRUEBAS: acepta móviles sin atestación de hardware (el simulador).
    #[arg(long)]
    allow_unattested: bool,
    /// No consultar la lista de revocación de Google al vincular (equipos sin Internet).
    #[arg(long)]
    no_revocation_check: bool,
    /// SOLO PRUEBAS: las acciones pedidas desde el móvil (bloquear, cerrar sesión, reiniciar,
    /// apagar) se comprueban y se registran, pero no se ejecutan.
    #[arg(long)]
    simulate_actions: bool,
    /// Solicitudes de acceso que un usuario puede iniciar por minuto (sudo, polkit, SSH) antes de que el
    /// PC deje de molestar al móvil: frena a quien repite intentos para cansar al usuario (S3).
    #[arg(long, default_value_t = 10)]
    rate_limit: usize,
    /// Segundos que se espera a que reconecte un móvil vinculado en «contraseña y móvil» (U4).
    #[arg(long, default_value_t = 12)]
    connect_grace: u64,
    /// Carpeta con la APK que acompaña al paquete (MobileLogin.apk y apk.json).
    #[arg(long, default_value = "/usr/share/mobilelogin")]
    apk_dir: PathBuf,
}

struct Phone {
    user: String,
    tx: mpsc::UnboundedSender<ToPhone>,
    conn: u64,
}

struct State {
    db: Mutex<rusqlite::Connection>,
    host_id: String,
    host_name: String,
    listen: SocketAddr,
    advertise: Option<String>,
    allow_unattested: bool,
    simulate_actions: bool,
    no_revocation_check: bool,
    rate_limit: usize,
    connect_grace: u64,
    /// Instantes de las últimas solicitudes de cada usuario (ventana de un minuto).
    recent_requests: Mutex<HashMap<String, std::collections::VecDeque<Instant>>>,
    /// APK incluida en el paquete del PC, si la hay.
    apk: Option<(ApkInfo, PathBuf)>,
    tls_pin: String,
    /// Móviles conectados ahora mismo, por id de dispositivo.
    phones: Mutex<HashMap<String, Phone>>,
    /// Solicitudes esperando decisión, por id de solicitud.
    waiters: Mutex<HashMap<String, oneshot::Sender<Outcome>>>,
    /// Ayudantes conectados que reciben los tokens (para el gestor de credenciales de GNOME).
    token_watchers: Mutex<Vec<mpsc::UnboundedSender<CtlResponse>>>,
    /// Redes de confianza (vacía: el móvil se acepta en cualquier red).
    trusted_networks: Mutex<Vec<TrustedNetwork>>,
    /// Retos de acciones pedidas desde los móviles, por identificador (un solo uso).
    actions: Mutex<HashMap<String, ActionChallenge>>,
    /// Plazos monótonos de solicitudes y acciones (hoja del orden de bloqueo: se toma el último).
    deadlines: Mutex<Deadlines>,
    /// Origen de cada solicitud (IP en SSH), solo en memoria y solo para mostrarlo al móvil.
    origins: Mutex<HashMap<String, (String, Instant)>>,
    next_conn: AtomicU64,
    my_uid: u32,
}

/// Plazos de las solicitudes y acciones medidos con el reloj MONÓTONO del equipo. El reloj de
/// pared (el de `expires_at`, que va firmado) puede saltar: un NTP falso o un cambio de hora a
/// mano lo llevaría hacia atrás y alargaría la validez de una solicitud ya vencida. Esto solo
/// acorta: si el plazo monótono venció, la solicitud no vale aunque el reloj de pared diga otra cosa.
/// Está en memoria; tras reiniciar el servicio quedan solo las comprobaciones con el reloj de pared.
#[derive(Default)]
struct Deadlines(HashMap<String, Instant>);

impl Deadlines {
    fn track(&mut self, id: &str, secs: i64, now: Instant) {
        // De paso se olvidan los vencidos hace más de un minuto.
        self.0.retain(|_, d| *d + Duration::from_secs(60) > now);
        self.0.insert(id.to_string(), now + Duration::from_secs(secs.max(0) as u64));
    }

    fn expired(&self, id: &str, now: Instant) -> bool {
        self.0.get(id).is_some_and(|d| now > *d)
    }

    fn forget(&mut self, id: &str) {
        self.0.remove(id);
    }
}

// Orden de bloqueo para evitar interbloqueos: db → phones → waiters.

/// Bloqueo que sobrevive a un pánico: si una tarea falla con el mutex tomado, los demás
/// siguen usando los datos en vez de fallar todos a partir de entonces (el servicio no se
/// cerraría, así que systemd tampoco lo reiniciaría). Los datos protegidos son mapas y la
/// conexión SQLite, que siguen siendo coherentes aunque una operación se interrumpa.
trait LockOk<T> {
    fn lock_ok(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> LockOk<T> for Mutex<T> {
    fn lock_ok(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

async fn send_json<S, T>(sink: &mut S, msg: &T) -> Result<()>
where
    S: Sink<String, Error = LinesCodecError> + Unpin,
    T: Serialize,
{
    sink.send(serde_json::to_string(msg)?).await?;
    Ok(())
}

async fn recv_json<S, T>(stream: &mut S) -> Result<Option<T>>
where
    S: Stream<Item = Result<String, LinesCodecError>> + Unpin,
    T: DeserializeOwned,
{
    match stream.next().await {
        None => Ok(None),
        Some(line) => Ok(Some(serde_json::from_str(&line?).context("mensaje JSON no válido")?)),
    }
}

/// Nombres admitidos (deben coincidir con `valid_name` del módulo PAM): letras, cifras, `.`, `_`, `-`,
/// y `@` y `$` (usuarios de dominio como `ana@empresa.com` o cuentas de equipo). Se evita `\\`
/// porque el módulo PAM escribe el JSON sin escapar nada.
fn valid_user_name(user: &str) -> bool {
    !user.is_empty() && user.len() <= 64 && user.chars().all(|c| c.is_ascii_alphanumeric() || "._-@$".contains(c))
}

fn user_exists(user: &str) -> bool {
    if !valid_user_name(user) {
        return false;
    }
    // NSS (getpwnam_r): también usuarios de LDAP/SSSD, no solo /etc/passwd.
    let Ok(cname) = std::ffi::CString::new(user) else { return false };
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let r = unsafe { libc::getpwnam_r(cname.as_ptr(), &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    r == 0 && !out.is_null()
}

// ---------------------------------------------------------------------------
// Móviles
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn pair_device(
    st: &State,
    nonce: &str,
    v: u32,
    secret: &str,
    name: &str,
    auth_pub: &str,
    conn_pub: &str,
    attestation: Option<&str>,
    conn_proof: &str,
    auth_proof: &str,
    auth_chain: Option<&Vec<String>>,
    conn_chain: Option<&Vec<String>>,
) -> Result<(String, String)> {
    ensure!(protocol_supported(v), "versión de protocolo no soportada");
    ensure!(
        !name.trim().is_empty() && name.len() <= 64 && !name.chars().any(char::is_control),
        "nombre de dispositivo no válido"
    );
    ensure!(auth_pub != conn_pub, "las dos claves del móvil deben ser distintas");
    // Primero lo barato: sin un código de emparejamiento vigente no se hace nada más (ni
    // atestación ni `curl`), así que quien no lo tiene no puede ocupar el servicio.
    ensure!(
        db::pairing_valid(&st.db.lock_ok(), &sha256_hex(secret))?,
        "código de emparejamiento no válido, ya usado o caducado"
    );
    let msg = pair_message(&st.host_id, nonce, secret, auth_pub, conn_pub);
    verify(conn_pub, &msg, conn_proof).context("prueba de la clave de conexión no válida")?;
    verify(auth_pub, &msg, auth_proof).context("prueba de la clave de autorización no válida")?;

    // Atestación de hardware: obligatoria salvo en modo de pruebas sin cadenas.
    let mut serials_csv = String::new();
    let att = if auth_chain.is_none() && conn_chain.is_none() && st.allow_unattested {
        format!("SIN VERIFICAR (modo pruebas): {}", attestation.unwrap_or("none"))
    } else {
        let signers = attest::expected_signers(
            st.apk.as_ref().and_then(|(i, _)| i.signer_sha256.as_deref()),
            st.allow_unattested,
        )?;
        match attest::verify_pairing(auth_chain, conn_chain, auth_pub, conn_pub, &unb64(nonce)?, &signers) {
            Ok(summary) => {
                let mut serials = attest::chain_serials(auth_chain.map(|v| v.as_slice()).unwrap_or(&[]))?;
                serials.extend(attest::chain_serials(conn_chain.map(|v| v.as_slice()).unwrap_or(&[]))?);
                serials_csv = serials.join(",");
                format!("{summary}{}", check_revocation(st, &serials)?)
            }
            // SOLO PRUEBAS (--allow-unattested): el emulador de Android da una cadena de atestación por software
            // que no termina en Google, y una app de depuración instalada al lado de la oficial (otro nombre de
            // paquete y otra firma) no pasa la comprobación de la app. En el servicio normal sigue siendo un error.
            Err(e) if st.allow_unattested => {
                format!("SIN VERIFICAR (modo pruebas): atestación no válida ({e:#})")
            }
            Err(e) => return Err(e),
        }
    };

    let db = st.db.lock_ok();
    let user = db::take_pairing(&db, &sha256_hex(secret))?
        .ok_or_else(|| anyhow!("código de emparejamiento no válido, ya usado o caducado"))?;
    let id = random_hex(8);
    db::insert_device(&db, &id, name, &user, auth_pub, conn_pub, &att, &serials_csv)?;
    db::audit(&db, "device_paired", Some(&user), Some(&id), None, &format!("{name}; atestación: {att}"))?;
    Ok((id, user))
}

/// Lista de estado de atestación de Google (certificados revocados).
const REVOCATION_URL: &str = "https://android.googleapis.com/attestation/status";
/// Sin Internet, una lista guardada sirve como mucho este tiempo.
const REVOCATION_MAX_AGE: i64 = 7 * 86_400;

/// Comprueba la revocación de los certificados de atestación al vincular. Sin Internet no
/// bloquea: usa la última lista guardada (hasta 7 días) o, si no hay, vincula igualmente y lo
/// anota. Nada de esto interviene en el inicio de sesión ni en la contraseña.
/// Devuelve el texto que se añade al resumen de la atestación.
fn check_revocation(st: &State, serials: &[String]) -> Result<String> {
    if st.no_revocation_check {
        return Ok("; revocación no comprobada (desactivada)".into());
    }
    let fresh = std::process::Command::new("curl")
        .args(["-fsS", "--max-time", "5", "--max-filesize", "10000000", "--proto", "=https", REVOCATION_URL])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .filter(|j| attest::revoked(j, &[]).is_ok());
    let db = st.db.lock_ok();
    let (list, when) = match fresh {
        Some(j) => {
            db::meta_set(&db, "revocation_list", &j)?;
            db::meta_set(&db, "revocation_ts", &now().to_string())?;
            (Some(j), now())
        }
        None => {
            let ts = db::meta_get(&db, "revocation_ts")?.and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
            let list = db::meta_get(&db, "revocation_list")?.filter(|_| now() - ts <= REVOCATION_MAX_AGE);
            (list, ts)
        }
    };
    drop(db);
    match list {
        Some(j) => {
            if let Some(why) = attest::revoked(&j, serials)? {
                bail!("Google ha revocado la atestación de este móvil ({why}); no se vincula");
            }
            let days = (now() - when) / 86_400;
            Ok(if days == 0 { "; revocación comprobada".into() } else { format!("; revocación comprobada (lista de hace {days} días)") })
        }
        None => Ok("; revocación no comprobada (sin Internet)".into()),
    }
}

/// Lee la APK que trae el paquete y comprueba que su SHA-256 coincide con apk.json.
fn load_apk(dir: &std::path::Path) -> Option<(ApkInfo, PathBuf)> {
    let info: ApkInfo = serde_json::from_str(&std::fs::read_to_string(dir.join("apk.json")).ok()?).ok()?;
    let path = dir.join("MobileLogin.apk");
    let bytes = std::fs::read(&path).ok()?;
    if sha256_bytes_hex(&bytes) != info.sha256 {
        eprintln!("aviso: la APK incluida no coincide con apk.json; no se ofrecerá");
        return None;
    }
    Some((info, path))
}

/// Envía la APK al móvil por la conexión ya autenticada, en trozos de 32 KiB.
async fn send_update<S>(st: &State, fr: &mut S) -> Result<()>
where
    S: Sink<String, Error = LinesCodecError> + Unpin,
{
    let Some((_, path)) = &st.apk else {
        return send_json(fr, &ToPhone::Error { message: "este PC no trae ninguna actualización".into() }).await;
    };
    let bytes = std::fs::read(path)?;
    let mut offset = 0usize;
    for chunk in bytes.chunks(32 * 1024) {
        let last = offset + chunk.len() == bytes.len();
        send_json(fr, &ToPhone::UpdateChunk { offset: offset as u64, data: b64(chunk), last }).await?;
        offset += chunk.len();
    }
    Ok(())
}

fn login(st: &State, nonce: &str, device_id: &str, proof: &str) -> Result<String> {
    let db = st.db.lock_ok();
    let d = db::get_device(&db, device_id)?.ok_or_else(|| anyhow!("dispositivo desconocido"))?;
    ensure!(!d.revoked, "dispositivo revocado");
    verify(&d.conn_pubkey, &conn_message(&st.host_id, nonce), proof).context("prueba de conexión no válida")?;
    db::audit(&db, "device_connected", Some(&d.user), Some(device_id), None, "")?;
    Ok(d.user)
}

fn handle_decision(
    st: &State,
    device_id: &str,
    request_id: &str,
    decision: Decision,
    signature: &str,
) -> Result<()> {
    // El `waiter` se retira dentro del mismo bloqueo de la base que la decisión: `authenticate`
    // hace lo mismo al vencer su plazo, así que o gana la decisión (y recibe el resultado) o
    // gana el vencimiento (y la decisión se rechaza). Nunca se emite un token por error.
    let (outcome, waiter) = {
        let db = st.db.lock_ok();
        let r = (|| -> Result<Outcome> {
            // El mensaje firmado se reconstruye desde la base de datos, nunca desde el móvil.
            let (ch, state) = db::get_request(&db, request_id)?.ok_or_else(|| anyhow!("solicitud desconocida"))?;
            if state != "pending" {
                bail!("la solicitud ya no está pendiente (estado: {state}); posible repetición");
            }
            if now() > ch.expires_at || st.deadlines.lock_ok().expired(request_id, Instant::now()) {
                db::finish_if_pending(&db, request_id, "expired")?;
                bail!("la solicitud ha caducado");
            }
            let d = db::get_device(&db, device_id)?.ok_or_else(|| anyhow!("dispositivo desconocido"))?;
            ensure!(!d.revoked, "dispositivo revocado");
            ensure!(d.user == ch.user, "este dispositivo no está autorizado para el usuario {}", ch.user);
            let msg = ch.signed_message(decision);
            match decision {
                // Aprobar exige la clave con biometría: es lo único que concede acceso.
                Decision::Approve => verify(&d.auth_pubkey, &msg, signature).context("firma no válida")?,
                // Rechazar no concede nada: vale la clave de autorización o la de conexión,
                // para poder rechazar sin tocar el sensor y pasar antes a la contraseña.
                Decision::Deny => verify(&d.auth_pubkey, &msg, signature)
                    .or_else(|_| verify(&d.conn_pubkey, &msg, signature))
                    .context("firma no válida")?,
            }
            let new_state = match decision {
                Decision::Approve => "approved",
                Decision::Deny => "denied",
            };
            ensure!(db::decide(&db, request_id, device_id, new_state)?, "la solicitud ya fue decidida");
            Ok(match decision {
                Decision::Approve => Outcome::Approved,
                Decision::Deny => Outcome::Denied,
            })
        })();
        match &r {
            Ok(o) => {
                let ev = if *o == Outcome::Approved { "request_approved" } else { "request_denied" };
                db::audit(&db, ev, None, Some(device_id), Some(request_id), "firma verificada")?;
            }
            Err(e) => {
                db::audit(&db, "decision_rejected", None, Some(device_id), Some(request_id), &format!("{e:#}"))?;
            }
        }
        let outcome = r?;
        st.deadlines.lock_ok().forget(request_id);
        (outcome, st.waiters.lock_ok().remove(request_id))
    };
    // Los demás móviles del usuario ya no necesitan mostrar el aviso.
    {
        let db = st.db.lock_ok();
        if let Some((ch, _)) = db::get_request(&db, request_id)? {
            let phones = st.phones.lock_ok();
            for (_, p) in phones.iter().filter(|(id, p)| p.user == ch.user && id.as_str() != device_id) {
                let _ = p.tx.send(ToPhone::Cancel { request_id: request_id.to_string() });
            }
        }
    }
    match waiter {
        Some(w) => {
            let _ = w.send(outcome);
        }
        // Solicitud sin bloqueo (login de GDM): la aprobación se convierte en un token de un
        // solo uso que el ayudante entrega a GNOME para que inicie la sesión.
        None if outcome == Outcome::Approved => issue_token(st, request_id)?,
        None => {}
    }
    Ok(())
}

/// Validez de un token de inicio de sesión, en segundos.
const TOKEN_TTL: i64 = 30;

fn issue_token(st: &State, request_id: &str) -> Result<()> {
    let token = random_b64(32);
    let user = {
        let db = st.db.lock_ok();
        let (ch, _) = db::get_request(&db, request_id)?.ok_or_else(|| anyhow!("solicitud desconocida"))?;
        db::insert_token(&db, &sha256_hex(&token), &ch.user, request_id, now() + TOKEN_TTL)?;
        db::audit(&db, "token_issued", Some(&ch.user), None, Some(request_id), "")?;
        ch.user
    };
    let mut watchers = st.token_watchers.lock_ok();
    watchers.retain(|w| w.send(CtlResponse::Token { token: token.clone(), user: user.clone() }).is_ok());
    if watchers.is_empty() {
        eprintln!("aviso: aprobación sin ayudante de credenciales conectado; el token no llega a GNOME");
    }
    Ok(())
}

/// Pide la aprobación al móvil sin esperar. Si el móvil aún no está conectado, la
/// solicitud queda pendiente y se le entrega en cuanto se conecte.
/// S3: ¿ha pedido ya este usuario demasiadas solicitudes en el último minuto? Cuenta la actual.
fn rate_limited(st: &State, user: &str) -> bool {
    let mut m = st.recent_requests.lock_ok();
    let q = m.entry(user.to_string()).or_default();
    while q.front().is_some_and(|t| t.elapsed() > Duration::from_secs(60)) {
        q.pop_front();
    }
    if q.len() >= st.rate_limit {
        return true;
    }
    q.push_back(Instant::now());
    false
}

/// Estado de la app de un móvil frente a la APK que trae este PC: `necesaria` (por debajo de la versión mínima
/// del paquete), `disponible` (hay una más nueva) u `ok`. Sin APK en el paquete o sin versión conocida, nada.
fn app_status(apk: Option<&ApkInfo>, code: Option<i64>) -> Option<String> {
    let (apk, code) = (apk?, code?);
    Some(
        if apk.min_app_version_code.is_some_and(|m| code < m) {
            "necesaria"
        } else if code < apk.version_code {
            "disponible"
        } else {
            "ok"
        }
        .to_string(),
    )
}

/// Vuelve a mirar la lista de revocación de Google para los móviles ya vinculados. Si la atestación de alguno aparece
/// revocada, lo anota una sola vez en el registro (`attestation_revoked`). Sin Internet no hace nada.
fn recheck_revocations(st: &State) {
    let todo = {
        let db = st.db.lock_ok();
        db::devices_to_recheck(&db).unwrap_or_default()
    };
    for (id, user, serials) in todo {
        if let Err(e) = check_revocation(st, &serials) {
            let msg = format!("{e:#}");
            if msg.contains("revocado") {
                let db = st.db.lock_ok();
                let _ = db::audit(&db, "attestation_revoked", Some(&user), Some(&id), None, &msg);
                let _ = db::mark_revoked_noted(&db, &id);
            }
        }
    }
}

/// Valor «yes» de CLAVE en /etc/mobilelogin/daemon.conf (líneas CLAVE=valor; se lee en cada uso, sin reiniciar).
fn conf_flag(key: &str) -> bool {
    std::fs::read_to_string("/etc/mobilelogin/daemon.conf").is_ok_and(|t| conf_flag_in(&t, key))
}

fn conf_flag_in(text: &str, key: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim();
        !l.starts_with('#') && l.split_once('=').is_some_and(|(k, v)| k.trim() == key && v.trim().eq_ignore_ascii_case("yes"))
    })
}

/// Guarda el origen de una solicitud (solo para mostrarlo) y olvida los de más de 10 minutos.
fn set_origin(st: &State, request_id: &str, origin: Option<&str>) {
    let mut m = st.origins.lock_ok();
    m.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(600));
    if let Some(o) = origin {
        m.insert(request_id.to_string(), (o.to_string(), Instant::now()));
    }
}

fn origin_of(st: &State, request_id: &str) -> Option<String> {
    st.origins.lock_ok().get(request_id).map(|(o, _)| o.clone())
}

fn notify(st: &State, user: &str, service: &str, timeout_s: u64, origin: Option<String>) -> Result<CtlResponse> {
    ensure!(user_exists(user), "el usuario «{user}» no existe");
    let timeout_s = timeout_s.clamp(10, 300) as i64;
    let db = st.db.lock_ok();
    let has_device = db::list_devices(&db)?.iter().any(|d| d.user == user && d.revoked_at.is_none());
    if !has_device {
        return Ok(CtlResponse::Result { outcome: Outcome::NoDevice, detail: "sin móviles vinculados".into() });
    }
    let phones = st.phones.lock_ok();
    let targets: Vec<_> = phones
        .iter()
        .filter(|(id, p)| p.user == user && db::device_active(&db, id).unwrap_or(false))
        .map(|(_, p)| p.tx.clone())
        .collect();
    // GDM reinicia la conversación a menudo: no repetir el aviso si hay uno reciente.
    if let Some(ch) = db::recent_pending(&db, user, service, now() - 20)? {
        return Ok(CtlResponse::Pending { request_id: ch.request_id.clone(), code: ch.display_code(), devices: targets.len() });
    }
    let t = now();
    let ch = AuthChallenge {
        request_id: random_hex(16),
        nonce: random_b64(32),
        host_id: st.host_id.clone(),
        user: user.to_string(),
        service: service.to_string(),
        created_at: t,
        expires_at: t + timeout_s,
    };
    db::insert_request(&db, &ch)?;
    st.deadlines.lock_ok().track(&ch.request_id, timeout_s, Instant::now());
    let origin = clean_origin(origin);
    set_origin(st, &ch.request_id, origin.as_deref());
    let detail = match &origin {
        Some(o) => format!("{service} (sin bloqueo) desde {o}"),
        None => format!("{service} (sin bloqueo)"),
    };
    db::audit(&db, "request_created", Some(user), None, Some(&ch.request_id), &detail)?;
    let code = ch.display_code();
    let sent = targets
        .iter()
        .filter(|tx| {
            tx.send(ToPhone::AuthRequest {
                challenge: ch.clone(),
                host_name: st.host_name.clone(),
                code: code.clone(),
                expires_in: Some(timeout_s),
                origin: origin.clone(),
            })
            .is_ok()
        })
        .count();
    Ok(CtlResponse::Pending { request_id: ch.request_id, code, devices: sent })
}

fn redeem(st: &State, token: &str) -> Result<CtlResponse> {
    let db = st.db.lock_ok();
    let (user, request_id) =
        db::redeem_token(&db, &sha256_hex(token))?.ok_or_else(|| anyhow!("token no válido, usado o caducado"))?;
    ensure!(db::consume(&db, &request_id)?, "la aprobación ya se había usado");
    db::audit(&db, "request_consumed", Some(&user), None, Some(&request_id), "con token (GDM)")?;
    Ok(CtlResponse::Redeemed { user })
}

fn cancel(st: &State, user: &str) -> Result<CtlResponse> {
    let db = st.db.lock_ok();
    let ids = db::cancel_pending_for_user(&db, user)?;
    if !ids.is_empty() {
        db::audit(&db, "request_cancelled", Some(user), None, None, &format!("{} solicitud(es)", ids.len()))?;
        let phones = st.phones.lock_ok();
        for p in phones.values().filter(|p| p.user == user) {
            for id in &ids {
                let _ = p.tx.send(ToPhone::Cancel { request_id: id.clone() });
            }
        }
    }
    Ok(CtlResponse::Cancelled { count: ids.len() })
}

/// Certificado TLS del PC: se crea una vez (ECDSA P-256, autofirmado) y se guarda en la
/// base de datos. Su huella es la que fija el móvil al emparejarse.
fn load_or_create_tls(c: &rusqlite::Connection) -> Result<(rustls::ServerConfig, String)> {
    let (cert, key) = match (db::meta_get(c, "tls_cert")?, db::meta_get(c, "tls_key")?) {
        (Some(cert), Some(key)) => (hex::decode(cert)?, hex::decode(key)?),
        _ => {
            let ck = rcgen::generate_simple_self_signed(vec![TLS_SERVER_NAME.to_string()])?;
            let cert = ck.cert.der().to_vec();
            let key = ck.signing_key.serialize_der();
            db::meta_set(c, "tls_cert", &hex::encode(&cert))?;
            db::meta_set(c, "tls_key", &hex::encode(&key))?;
            db::audit(c, "tls_cert_created", None, None, None, &cert_pin(&cert))?;
            (cert, key)
        }
    };
    let pin = cert_pin(&cert);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
        )?;
    cfg.alpn_protocols = vec![ALPN.to_vec()];
    Ok((cfg, pin))
}

async fn handle_phone<S>(st: Arc<State>, stream: S, peer: SocketAddr) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut fr = Framed::new(stream, LinesCodec::new_with_max_length(MAX_LINE));
    let nonce = random_b64(32);
    send_json(
        &mut fr,
        &ToPhone::ServerHello {
            v: PROTOCOL_VERSION,
            host_id: st.host_id.clone(),
            host_name: st.host_name.clone(),
            nonce: nonce.clone(),
        },
    )
    .await?;

    // Al vincular, entre el saludo y el primer mensaje el móvil crea sus claves y pide la
    // huella: se dan 90 s. Un cliente que no envía nada solo ocupa una de las plazas de
    // móviles (no las del socket de control que usa PAM).
    let first: FromPhone = match tokio::time::timeout(Duration::from_secs(90), recv_json(&mut fr)).await {
        Ok(r) => match r? {
            Some(m) => m,
            None => return Ok(()),
        },
        Err(_) => return Ok(()),
    };

    let mut pending_update: Option<ToPhone> = None;
    // La app de este móvil es más antigua que la mínima del paquete: puede actualizarse, pero no aprobar.
    let mut update_required = false;
    let (device_id, user) = match first {
        FromPhone::Pair {
            v,
            secret,
            device_name,
            auth_pubkey,
            conn_pubkey,
            attestation,
            conn_proof,
            auth_proof,
            auth_attestation,
            conn_attestation,
        } => {
            // Verifica certificados y puede ejecutar `curl` (hasta 5 s): se avisa al ejecutor
            // para que no deje sin hilos a los demás (PAM incluido).
            let reply = match tokio::task::block_in_place(|| pair_device(
                &st, &nonce, v, &secret, &device_name, &auth_pubkey, &conn_pubkey,
                attestation.as_deref(), &conn_proof, &auth_proof,
                auth_attestation.as_ref(), conn_attestation.as_ref(),
            )) {
                Ok((device_id, user)) => {
                    // S2: avisa a los demás móviles de este usuario de que se ha vinculado uno nuevo.
                    let aviso = ToPhone::Notice {
                        message: format!("Se ha vinculado un móvil nuevo («{}») a {}. Si no has sido tú, quítalo en el PC.", device_name, user),
                    };
                    for (id, p) in st.phones.lock_ok().iter() {
                        if *id != device_id && p.user == user {
                            let _ = p.tx.send(aviso.clone());
                        }
                    }
                    ToPhone::Paired { device_id, user }
                }
                Err(e) => {
                    let db = st.db.lock_ok();
                    audit_unauth(&db, "pair_failed", None, &format!("{peer}: {e:#}"))?;
                    ToPhone::Error { message: format!("{e:#}") }
                }
            };
            send_json(&mut fr, &reply).await?;
            return Ok(());
        }
        FromPhone::Login { device_id, proof, app_version_code, app_version_name } => match login(&st, &nonce, &device_id, &proof) {
            Ok(user) => {
                if let Some(v) = &app_version_name {
                    let db = st.db.lock_ok();
                    db::set_app_version(&db, &device_id, v)?;
                }
                if let Some(code) = app_version_code {
                    let db = st.db.lock_ok();
                    db::set_app_version_code(&db, &device_id, code)?;
                }
                // Si el PC trae una app más nueva, se le ofrece al móvil.
                if let (Some((info, _)), Some(code)) = (&st.apk, app_version_code) {
                    update_required = info.min_app_version_code.is_some_and(|m| code < m);
                }
                if let (Some((info, path)), Some(code)) = (&st.apk, app_version_code) {
                    if code < info.version_code {
                        pending_update = Some(ToPhone::UpdateAvailable {
                            version_name: info.version_name.clone(),
                            version_code: info.version_code,
                            size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
                            sha256: info.sha256.clone(),
                            required: update_required,
                        });
                    }
                }
                (device_id, user)
            }
            Err(e) => {
                {
                    let db = st.db.lock_ok();
                    audit_unauth(&db, "login_failed", Some(&device_id), &format!("{peer}: {e:#}"))?;
                }
                send_json(&mut fr, &ToPhone::Error { message: format!("{e:#}") }).await?;
                return Ok(());
            }
        },
        FromPhone::Decision { .. }
        | FromPhone::Ping
        | FromPhone::GetUpdate
        | FromPhone::CheckUpdate { .. }
        | FromPhone::ActionRequest { .. }
        | FromPhone::ActionConfirm { .. }
        | FromPhone::GetActivity
        | FromPhone::Report { .. }
        | FromPhone::Unknown => {
            send_json(&mut fr, &ToPhone::Error { message: "primero hay que iniciar sesión".into() }).await?;
            return Ok(());
        }
    };

    send_json(&mut fr, &ToPhone::LoggedIn { device_id: device_id.clone(), user: user.clone() }).await?;
    if let Some(u) = pending_update.take() {
        send_json(&mut fr, &u).await?;
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    let conn = st.next_conn.fetch_add(1, Ordering::Relaxed);
    // Solicitudes que llegaron mientras el móvil no estaba conectado (p. ej., al arrancar el PC).
    let waiting = {
        let db = st.db.lock_ok();
        db::pending_for_user(&db, &user)?
    };
    for ch in waiting {
        let code = ch.display_code();
        // Los segundos que quedan, con el reloj monótono si lo conocemos y, si no, con el de pared.
        let left = {
            let d = st.deadlines.lock_ok();
            if d.expired(&ch.request_id, Instant::now()) {
                continue;
            }
            d.0.get(&ch.request_id)
                .map(|dl| dl.saturating_duration_since(Instant::now()).as_secs() as i64)
                .unwrap_or_else(|| (ch.expires_at - now()).max(0))
        };
        let origin = origin_of(&st, &ch.request_id);
        let _ = tx.send(ToPhone::AuthRequest { challenge: ch, host_name: st.host_name.clone(), code, expires_in: Some(left), origin });
    }
    st.phones.lock_ok().insert(device_id.clone(), Phone { user, tx, conn });

    let mut unknown_msgs = 0u32;
    let result = async {
        loop {
            tokio::select! {
                out = rx.recv() => match out {
                    Some(m) => send_json(&mut fr, &m).await?,
                    // El remitente desaparece al revocar el dispositivo: se cierra la conexión.
                    None => break,
                },
                inc = recv_json::<_, FromPhone>(&mut fr) => match inc? {
                    None => break,
                    // Un tipo de mensaje que este PC no conoce (móvil más nuevo): se ignora sin cerrar la
                    // conexión (compatibilidad N y N-1), hasta 50 por conexión.
                    Some(FromPhone::Unknown) => {
                        unknown_msgs += 1;
                        if unknown_msgs > 50 { break; }
                    }
                    Some(FromPhone::Decision { request_id, decision, signature }) => {
                        let reply = match if update_required {
                            Err(anyhow!("hay que actualizar la app del móvil antes de aprobar"))
                        } else {
                            handle_decision(&st, &device_id, &request_id, decision, &signature)
                        } {
                            Ok(()) => ToPhone::DecisionResult { request_id, accepted: true, reason: "aceptada".into() },
                            Err(e) => ToPhone::DecisionResult { request_id, accepted: false, reason: format!("{e:#}") },
                        };
                        send_json(&mut fr, &reply).await?;
                    }
                    Some(FromPhone::Ping) => send_json(&mut fr, &ToPhone::Pong).await?,
                    Some(FromPhone::CheckUpdate { app_version_code }) => {
                        // «Buscar actualización» en el móvil: se contesta solo si este PC trae una app más nueva.
                        if let Some((info, path)) = &st.apk {
                            if app_version_code < info.version_code {
                                let required = info.min_app_version_code.is_some_and(|m| app_version_code < m);
                                send_json(&mut fr, &ToPhone::UpdateAvailable {
                                    version_name: info.version_name.clone(),
                                    version_code: info.version_code,
                                    size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
                                    sha256: info.sha256.clone(),
                                    required,
                                }).await?;
                            }
                        }
                    }
                    Some(FromPhone::GetUpdate) => {
                        {
                            let db = st.db.lock_ok();
                            db::audit(&db, "update_sent", None, Some(&device_id), None, "")?;
                        }
                        send_update(&st, &mut fr).await?
                    }
                    Some(FromPhone::ActionRequest { action }) => {
                        // `id` y `loginctl` son procesos externos: no bloquean un hilo del ejecutor.
                        let reply = tokio::task::block_in_place(|| action_request(&st, &device_id, action))
                            .unwrap_or_else(|e| ToPhone::ActionResult { action_id: String::new(), ok: false, message: format!("{e:#}") });
                        send_json(&mut fr, &reply).await?
                    }
                    Some(FromPhone::ActionConfirm { action_id, signature }) => {
                        match action_confirm(&st, &device_id, &action_id, &signature) {
                            Ok(ch) => {
                                let done = ToPhone::ActionResult { action_id, ok: true, message: action_done(ch.action).into() };
                                send_json(&mut fr, &done).await?;
                                if ch.action == PcAction::Unpair {
                                    let _ = revoke(&st, &device_id);
                                    // Cierre ordenado: avisa del fin (TLS close_notify) y lee lo que el
                                    // móvil ya hubiera enviado. Cerrar de golpe con datos sin leer hace
                                    // que Linux corte con un reset y el móvil puede perder la respuesta.
                                    let _ = tokio::time::timeout(Duration::from_secs(2), async {
                                        let _ = SinkExt::<String>::close(&mut fr).await;
                                        while let Some(Ok(_)) = fr.next().await {}
                                    })
                                    .await;
                                    break;
                                }
                                if st.simulate_actions {
                                    log_limited(&format!("acción {} (simulada, no se ejecuta)", ch.action.as_str()));
                                } else {
                                    run_action(ch.action, ch.user);
                                }
                            }
                            Err(e) => {
                                let r = ToPhone::ActionResult { action_id, ok: false, message: format!("{e:#}") };
                                send_json(&mut fr, &r).await?
                            }
                        }
                    }
                    Some(FromPhone::Report { request_id }) => {
                        // «No he sido yo»: solo se anota, y solo si la solicitud era de este usuario.
                        let db = st.db.lock_ok();
                        let owner = user_of(&db, &device_id)?;
                        if let Some((ch, _)) = db::get_request(&db, &request_id)? {
                            if ch.user == owner {
                                db::audit(&db, "request_reported", Some(&owner), Some(&device_id), Some(&request_id),
                                          &format!("«no he sido yo»: {}", ch.service))?;
                            }
                        }
                    }
                    Some(FromPhone::GetActivity) => {
                        let entries = {
                            let db = st.db.lock_ok();
                            db::list_audit_for(&db, &user_of(&db, &device_id)?, &device_id, 100)?
                        };
                        send_json(&mut fr, &ToPhone::Activity { entries }).await?
                    }
                    Some(_) => send_json(&mut fr, &ToPhone::Error { message: "mensaje inesperado".into() }).await?,
                },
            }
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;

    let mut phones = st.phones.lock_ok();
    if phones.get(&device_id).map(|p| p.conn) == Some(conn) {
        phones.remove(&device_id);
    }
    result
}

// ---------------------------------------------------------------------------
// Control
// ---------------------------------------------------------------------------

/// IP que debe usar el móvil: la configurada, la de escucha si es concreta o, si se
/// escucha en todas las interfaces, la IP de la red local por la que sale el tráfico.
fn advertised_addr(st: &State) -> String {
    if let Some(a) = &st.advertise {
        return a.clone();
    }
    let ip = st.listen.ip();
    if !ip.is_unspecified() {
        return ip.to_string();
    }
    // Conectar un socket UDP no envía nada: solo pregunta al sistema qué IP usaría.
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr())
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

fn pair_start(st: &State, user: &str, addr: Option<String>) -> Result<CtlResponse> {
    ensure!(user_exists(user), "el usuario «{user}» no existe en este sistema");
    let secret = random_b64(32);
    let db = st.db.lock_ok();
    db::insert_pairing(&db, &sha256_hex(&secret), user, now() + PAIRING_TTL)?;
    db::audit(&db, "pairing_started", Some(user), None, None, "")?;
    Ok(CtlResponse::Pairing {
        payload: PairingPayload {
            v: PROTOCOL_VERSION,
            host_id: st.host_id.clone(),
            host_name: st.host_name.clone(),
            addr: addr.unwrap_or_else(|| advertised_addr(st)),
            port: st.listen.port(),
            secret,
            tls_pin: st.tls_pin.clone(),
        },
        expires_in: PAIRING_TTL,
    })
}

/// Usuario al que pertenece un móvil.
fn user_of(db: &rusqlite::Connection, device_id: &str) -> Result<String> {
    Ok(db::get_device(db, device_id)?.ok_or_else(|| anyhow!("dispositivo desconocido"))?.user)
}

/// ¿El usuario es administrador (grupos sudo, admin o wheel)?
fn is_admin(user: &str) -> bool {
    std::process::Command::new("id")
        .args(["-nG", "--", user])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|g| ["sudo", "admin", "wheel"].contains(&g)))
        .unwrap_or(false)
}

/// Sesiones de `user` según logind; con `graphical`, solo las que tienen pantalla (X11 o
/// Wayland), que son las únicas que se pueden bloquear.
fn user_sessions(user: &str, graphical: bool) -> Vec<String> {
    let Ok(o) = std::process::Command::new("loginctl").args(["list-sessions", "--no-legend"]).output() else {
        return vec![];
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 3 && f[2] == user).then(|| f[0].to_string())
        })
        .filter(|id| {
            !graphical
                || std::process::Command::new("loginctl")
                    .args(["show-session", id, "-p", "Type", "--value"])
                    .output()
                    .map(|o| matches!(String::from_utf8_lossy(&o.stdout).trim(), "x11" | "wayland" | "mir"))
                    .unwrap_or(false)
        })
        .collect()
}

/// Tiempo para poner la huella tras pedir una acción.
const ACTION_TTL: i64 = 60;

/// El móvil pide una acción: se crea un reto de un solo uso ligado a este móvil.
fn action_request(st: &State, device_id: &str, action: PcAction) -> Result<ToPhone> {
    let user = {
        let db = st.db.lock_ok();
        let d = db::get_device(&db, device_id)?.ok_or_else(|| anyhow!("dispositivo desconocido"))?;
        ensure!(!d.revoked, "dispositivo revocado");
        d.user
    };
    if action.needs_admin() {
        ensure!(is_admin(&user), "{user} no es administrador de este equipo: no puede reiniciarlo ni apagarlo");
    }
    // Se comprueba antes de pedir la huella: así el móvil dice la verdad sobre lo que pasará.
    if !st.simulate_actions {
        match action {
            PcAction::Lock => ensure!(!user_sessions(&user, true).is_empty(), "{user} no tiene ninguna sesión abierta en pantalla que bloquear"),
            PcAction::Logout => ensure!(!user_sessions(&user, false).is_empty(), "{user} no tiene ninguna sesión abierta"),
            _ => {}
        }
    }
    let t = now();
    let ch = ActionChallenge {
        action_id: random_hex(16),
        action,
        nonce: random_b64(32),
        host_id: st.host_id.clone(),
        device_id: device_id.to_string(),
        user,
        expires_at: t + ACTION_TTL,
    };
    {
        let mut a = st.actions.lock_ok();
        a.retain(|_, c| c.expires_at >= t);
        // Como mucho unas pocas pendientes por móvil: no hace falta más y evita acumularlas.
        ensure!(a.values().filter(|c| c.device_id == device_id).count() < 4, "demasiadas acciones pendientes");
        a.insert(ch.action_id.clone(), ch.clone());
        st.deadlines.lock_ok().track(&ch.action_id, ACTION_TTL, Instant::now());
    }
    let db = st.db.lock_ok();
    db::audit(&db, "action_requested", Some(&ch.user), Some(device_id), None, action.as_str())?;
    Ok(ToPhone::ActionChallenge { challenge: ch })
}

/// Firma de un reto de acción: solo vale la clave de autorización (huella) del mismo móvil.
fn action_confirm(st: &State, device_id: &str, action_id: &str, signature: &str) -> Result<ActionChallenge> {
    // Se retira antes de comprobar nada: un reto nunca se puede usar dos veces.
    let ch = st.actions.lock_ok().remove(action_id).ok_or_else(|| anyhow!("acción desconocida, ya usada o caducada"))?;
    let db = st.db.lock_ok();
    let r = (|| -> Result<()> {
        ensure!(ch.device_id == device_id, "la acción es de otro móvil");
        ensure!(now() <= ch.expires_at, "la acción ha caducado");
        ensure!(!st.deadlines.lock_ok().expired(action_id, Instant::now()), "la acción ha caducado");
        let d = db::get_device(&db, device_id)?.ok_or_else(|| anyhow!("dispositivo desconocido"))?;
        ensure!(!d.revoked, "dispositivo revocado");
        ensure!(d.user == ch.user, "el móvil ya no es de {}", ch.user);
        verify(&d.auth_pubkey, &ch.signed_message(), signature).context("firma no válida")?;
        Ok(())
    })();
    match &r {
        Ok(()) => db::audit(&db, &format!("action_{}", ch.action.as_str()), Some(&ch.user), Some(device_id), None, "")?,
        Err(e) => db::audit(&db, "action_rejected", Some(&ch.user), Some(device_id), None, &format!("{}: {e:#}", ch.action.as_str()))?,
    }
    r.map(|()| ch)
}

fn action_done(a: PcAction) -> &'static str {
    match a {
        PcAction::Lock => "Pantalla bloqueada",
        PcAction::Logout => "Sesión cerrada",
        PcAction::Reboot => "Reiniciando el equipo",
        PcAction::Poweroff => "Apagando el equipo",
        PcAction::Unpair => "Móvil quitado de este PC",
    }
}

/// Ejecuta una acción ya autorizada (firma comprobada).
fn run_action(action: PcAction, user: String) {
    std::thread::spawn(move || {
        let run = |args: &[&str]| {
            let r = std::process::Command::new(args[0]).args(&args[1..]).status();
            if !matches!(r, Ok(s) if s.success()) {
                log_limited(&format!("acción {}: falló {:?}", action.as_str(), args));
            }
        };
        match action {
            PcAction::Lock | PcAction::Logout => {
                if action == PcAction::Logout {
                    return run(&["loginctl", "terminate-user", "--", &user]);
                }
                // Bloquea solo las sesiones con pantalla de ese usuario.
                for id in user_sessions(&user, true) {
                    run(&["loginctl", "lock-session", &id]);
                }
            }
            PcAction::Reboot | PcAction::Poweroff => {
                // Un momento para que la respuesta llegue al móvil antes de apagar la red.
                std::thread::sleep(Duration::from_secs(2));
                run(&["systemctl", if action == PcAction::Reboot { "reboot" } else { "poweroff" }]);
            }
            PcAction::Unpair => {}
        }
    });
}

fn revoke(st: &State, device_id: &str) -> Result<CtlResponse> {
    let db = st.db.lock_ok();
    ensure!(db::revoke(&db, device_id)?, "dispositivo desconocido o ya revocado");
    db::audit(&db, "device_revoked", None, Some(device_id), None, "")?;
    // Soltar el canal cierra la conexión abierta de ese móvil.
    st.phones.lock_ok().remove(device_id);
    Ok(CtlResponse::Revoked { device_id: device_id.to_string() })
}

async fn authenticate<S>(
    st: &Arc<State>,
    fr: &mut S,
    user: String,
    service: String,
    timeout_s: u64,
    origin: Option<String>,
    require: bool,
) -> Result<()>
where
    S: Sink<String, Error = LinesCodecError> + Unpin,
{
    let timeout_s = timeout_s.clamp(3, 120);
    if rate_limited(st, &user) {
        {
            let db = st.db.lock_ok();
            db::audit(&db, "request_rate_limited", Some(&user), None, None, &service)?;
        }
        return send_json(
            fr,
            &CtlResponse::Result {
                outcome: Outcome::Denied,
                detail: "demasiadas solicitudes seguidas; espera un minuto o usa la contraseña".into(),
            },
        )
        .await;
    }
    let t = now();
    let ch = AuthChallenge {
        request_id: random_hex(16),
        nonce: random_b64(32),
        host_id: st.host_id.clone(),
        user: user.clone(),
        service,
        created_at: t,
        expires_at: t + timeout_s as i64,
    };
    let code = ch.display_code();

    // U4: en «contraseña y móvil», un móvil vinculado que todavía no ha reconectado (en segundo plano
    // tarda hasta 60 s) recibe un margen corto antes de dar la solicitud por perdida. Sin móviles
    // vinculados no se espera; en «móvil o contraseña» tampoco (la contraseña sirve al instante).
    let waited = if require {
        let has_device = {
            let db = st.db.lock_ok();
            db::list_devices(&db)?.iter().any(|d| d.user == user && d.revoked_at.is_none())
        };
        let limit = Duration::from_secs(st.connect_grace.min(timeout_s.saturating_sub(2)));
        let start = Instant::now();
        while has_device && start.elapsed() < limit {
            let connected = {
                let db = st.db.lock_ok();
                st.phones.lock_ok().iter().any(|(id, p)| p.user == user && db::device_active(&db, id).unwrap_or(false))
            };
            if connected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        start.elapsed().as_secs()
    } else {
        0
    };
    // El tiempo esperado se descuenta del plazo: el módulo PAM solo espera `timeout` + 5 s en total.
    let timeout_s = timeout_s.saturating_sub(waited).max(3);
    let targets: Vec<mpsc::UnboundedSender<ToPhone>> = {
        let db = st.db.lock_ok();
        db::insert_request(&db, &ch)?;
        st.deadlines.lock_ok().track(&ch.request_id, timeout_s as i64, Instant::now());
        set_origin(st, &ch.request_id, origin.as_deref());
        let detail = match &origin {
            Some(o) => format!("{} desde {o}", ch.service),
            None => ch.service.clone(),
        };
        db::audit(&db, "request_created", Some(&user), None, Some(&ch.request_id), &detail)?;
        let phones = st.phones.lock_ok();
        phones
            .iter()
            .filter(|(id, p)| p.user == user && db::device_active(&db, id).unwrap_or(false))
            .map(|(_, p)| p.tx.clone())
            .collect()
    };

    if targets.is_empty() {
        {
            let db = st.db.lock_ok();
            db::finish_if_pending(&db, &ch.request_id, "no_device")?;
            db::audit(&db, "request_no_device", Some(&user), None, Some(&ch.request_id), "")?;
        }
        return send_json(
            fr,
            &CtlResponse::Result {
                outcome: Outcome::NoDevice,
                detail: "no hay ningún móvil conectado para este usuario".into(),
            },
        )
        .await;
    }

    let (wtx, mut wrx) = oneshot::channel();
    st.waiters.lock_ok().insert(ch.request_id.clone(), wtx);
    let sent = targets
        .iter()
        .filter(|tx| {
            tx.send(ToPhone::AuthRequest {
                challenge: ch.clone(),
                host_name: st.host_name.clone(),
                code: code.clone(),
                expires_in: Some(timeout_s as i64),
                origin: origin.clone(),
            })
            .is_ok()
        })
        .count();
    send_json(fr, &CtlResponse::Pending { request_id: ch.request_id.clone(), code, devices: sent }).await?;

    let (outcome, detail) = match tokio::time::timeout(Duration::from_secs(timeout_s), &mut wrx).await {
        Ok(Ok(Outcome::Approved)) => {
            let db = st.db.lock_ok();
            if db::consume(&db, &ch.request_id)? {
                db::audit(&db, "request_consumed", Some(&user), None, Some(&ch.request_id), "")?;
                (Outcome::Approved, "aprobada con la huella en el móvil".to_string())
            } else {
                (Outcome::Error, "la aprobación ya se había usado".to_string())
            }
        }
        Ok(Ok(Outcome::Denied)) => (Outcome::Denied, "rechazada en el móvil".to_string()),
        Ok(Ok(o)) => (o, String::new()),
        _ => {
            // Con el bloqueo de la base, igual que `handle_decision`: o vence la solicitud o
            // ya la había decidido el móvil (y entonces el resultado está en el canal).
            let db = st.db.lock_ok();
            st.waiters.lock_ok().remove(&ch.request_id);
            let expired = db::finish_if_pending(&db, &ch.request_id, "expired")?;
            match (expired, wrx.try_recv()) {
                (false, Ok(Outcome::Approved)) if db::consume(&db, &ch.request_id)? => {
                    db::audit(&db, "request_consumed", Some(&user), None, Some(&ch.request_id), "")?;
                    (Outcome::Approved, "aprobada con la huella en el móvil".to_string())
                }
                (false, Ok(Outcome::Denied)) => (Outcome::Denied, "rechazada en el móvil".to_string()),
                _ => {
                    db::audit(&db, "request_expired", Some(&user), None, Some(&ch.request_id), "")?;
                    (Outcome::Expired, "nadie respondió a tiempo".to_string())
                }
            }
        }
    };
    send_json(fr, &CtlResponse::Result { outcome, detail }).await
}

/// Nombre de usuario de un uid (NSS: también usuarios de LDAP/SSSD).
fn user_name(uid: u32) -> Option<String> {
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let r = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if r != 0 || out.is_null() {
        return None;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(pw.pw_name) };
    name.to_str().ok().map(str::to_string)
}

/// Red actual: MAC de la puerta de enlace por defecto (IPv4), leída de /proc (sin netlink,
/// que el aislamiento del servicio no permite). None si no hay ruta o el router no está en
/// la tabla ARP.
fn current_network() -> Option<String> {
    let route = std::fs::read_to_string("/proc/net/route").ok()?;
    let (iface, gw) = route.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let flags = u32::from_str_radix(f.get(3)?, 16).ok()?;
        // Destino 0.0.0.0 con puerta de enlace (RTF_GATEWAY = 0x2).
        (f.get(1)? == &"00000000" && flags & 0x2 != 0).then(|| {
            let g = u32::from_str_radix(f[2], 16).ok()?;
            Some((f[0].to_string(), std::net::Ipv4Addr::from(g.to_le_bytes())))
        })?
    })?;
    let arp = std::fs::read_to_string("/proc/net/arp").ok()?;
    arp.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() >= 6 && f[0] == gw.to_string() && f[5] == iface && f[3] != "00:00:00:00:00:00")
            .then(|| f[3].to_lowercase())
    })
}

/// ¿Se acepta ahora al móvil? Sin redes de confianza, siempre.
fn network_allowed(st: &State) -> bool {
    let trusted = st.trusted_networks.lock_ok();
    trusted.is_empty() || current_network().is_some_and(|n| trusted.iter().any(|t| t.id == n))
}

fn save_networks(st: &State, list: &[TrustedNetwork]) -> Result<()> {
    let db = st.db.lock_ok();
    db::meta_set(&db, "trusted_networks", &serde_json::to_string(list)?)
}

/// Máximo de conexiones simultáneas de móviles.
const MAX_PHONE_CONNS: usize = 128;

/// Cupos del socket de control. PAM (sudo, polkit, GDM) siempre llama como root, así que
/// root tiene un cupo propio que los demás usuarios no pueden ocupar; además, cada usuario
/// sin privilegios tiene un tope para que uno solo no agote el cupo compartido.
const MAX_CTL_PRIVILEGED: usize = 128;
const MAX_CTL_UNPRIVILEGED: usize = 64;
const MAX_CTL_PER_UID: usize = 8;
/// Tiempo para recibir la primera petición de una conexión de control. Los clientes
/// legítimos (PAM, mobilelogin-ctl) la envían nada más conectar.
const CTL_FIRST_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Conexiones de control abiertas por cada uid sin privilegios.
type UidCounts = Arc<Mutex<HashMap<u32, usize>>>;

/// Reparto de los cupos del socket de control (ver constantes anteriores).
struct CtlLimits {
    privileged: Arc<tokio::sync::Semaphore>,
    unprivileged: Arc<tokio::sync::Semaphore>,
    per_uid: UidCounts,
    per_uid_max: usize,
}

/// Plaza ocupada por una conexión de control; se libera al soltarla.
struct CtlPermit {
    _slot: tokio::sync::OwnedSemaphorePermit,
    uid_slot: Option<(u32, UidCounts)>,
}

impl Drop for CtlPermit {
    fn drop(&mut self) {
        if let Some((uid, map)) = self.uid_slot.take() {
            let mut m = map.lock_ok();
            if let Some(n) = m.get_mut(&uid) {
                *n -= 1;
                if *n == 0 {
                    m.remove(&uid);
                }
            }
        }
    }
}

impl CtlLimits {
    fn new(privileged: usize, unprivileged: usize, per_uid: usize) -> Self {
        Self {
            privileged: Arc::new(tokio::sync::Semaphore::new(privileged)),
            unprivileged: Arc::new(tokio::sync::Semaphore::new(unprivileged)),
            per_uid: Arc::new(Mutex::new(HashMap::new())),
            per_uid_max: per_uid,
        }
    }

    /// Plaza para una conexión de `uid`, o None si su cupo está lleno.
    fn try_admit(&self, uid: u32, privileged: bool) -> Option<CtlPermit> {
        if privileged {
            let slot = self.privileged.clone().try_acquire_owned().ok()?;
            return Some(CtlPermit { _slot: slot, uid_slot: None });
        }
        let mut m = self.per_uid.lock_ok();
        let n = m.entry(uid).or_insert(0);
        if *n >= self.per_uid_max {
            return None;
        }
        let slot = self.unprivileged.clone().try_acquire_owned().ok()?;
        *n += 1;
        Some(CtlPermit { _slot: slot, uid_slot: Some((uid, self.per_uid.clone())) })
    }
}

/// Fallos de acceso sin autenticar que se anotan en la auditoría por minuto. Cualquier cliente
/// TLS puede provocarlos; sin tope, una avalancha llenaría el disco y desplazaría de la
/// auditoría (limitada a 50 000 filas) los registros legítimos.
const MAX_FAILED_AUDIT_PER_MIN: u32 = 20;

struct FailLimiter {
    minute: i64,
    count: u32,
    dropped: u32,
}

impl FailLimiter {
    /// ¿Se anota este fallo? Devuelve también cuántos se omitieron en el minuto anterior
    /// (para dejar una sola fila de resumen).
    fn admit(&mut self, t: i64) -> (bool, u32) {
        let mut previous = 0;
        if t / 60 != self.minute {
            previous = self.dropped;
            *self = FailLimiter { minute: t / 60, count: 0, dropped: 0 };
        }
        if self.count < MAX_FAILED_AUDIT_PER_MIN {
            self.count += 1;
            (true, previous)
        } else {
            self.dropped += 1;
            (false, previous)
        }
    }
}

static FAILED_AUDIT: Mutex<FailLimiter> = Mutex::new(FailLimiter { minute: 0, count: 0, dropped: 0 });

/// Anota un fallo de un cliente sin autenticar (`login_failed`, `pair_failed`) con límite.
fn audit_unauth(db: &rusqlite::Connection, event: &str, device_id: Option<&str>, detail: &str) -> Result<()> {
    let (admitted, previous) = FAILED_AUDIT.lock_ok().admit(now());
    if previous > 0 {
        db::audit(db, "failed_attempts_omitted", None, None, None, &format!("{previous} intentos fallidos sin anotar en el minuto anterior"))?;
    }
    if admitted {
        db::audit(db, event, None, device_id, None, detail)?;
    }
    Ok(())
}

/// Registro con límite: como mucho 30 mensajes por minuto, para que una avalancha de
/// conexiones no llene el disco con el registro.
fn log_limited(msg: &str) {
    use std::sync::atomic::AtomicI64;
    static WINDOW: AtomicI64 = AtomicI64::new(0);
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let minute = now() / 60;
    if WINDOW.swap(minute, Ordering::Relaxed) != minute {
        let dropped = COUNT.swap(0, Ordering::Relaxed).saturating_sub(30);
        if dropped > 0 {
            eprintln!("(se omitieron {dropped} mensajes repetidos en el último minuto)");
        }
    }
    if COUNT.fetch_add(1, Ordering::Relaxed) < 30 {
        eprintln!("{msg}");
    }
}

async fn handle_ctl(st: Arc<State>, stream: UnixStream) -> Result<()> {
    let uid = stream.peer_cred()?.uid();
    let mut fr = Framed::new(stream, LinesCodec::new_with_max_length(MAX_LINE));
    // Permisos según quién llama (SO_PEERCRED):
    //  - root (o el usuario del servicio en pruebas): todo, incluido pedir autenticaciones.
    //  - cualquier otro usuario: ver SUS móviles y SU actividad, y quitar SUS móviles.
    //    Añadir un móvil da acceso, así que exige root (la interfaz usa pkexec).
    let caller: Option<String> = if uid == 0 || uid == st.my_uid {
        None
    } else {
        // Un uid sin nombre (p. ej. usuario dinámico de systemd) no tiene móviles: solo
        // puede pedir datos públicos como Info.
        Some(user_name(uid).unwrap_or_default())
    };
    // Sin plazo, un cliente que conecta y no envía nada ocuparía su plaza para siempre.
    let req: CtlRequest = match tokio::time::timeout(CTL_FIRST_REQUEST_TIMEOUT, recv_json(&mut fr)).await {
        Ok(r) => match r? {
            Some(r) => r,
            None => return Ok(()),
        },
        Err(_) => bail!("uid {uid}: sin petición en {} s; se cierra", CTL_FIRST_REQUEST_TIMEOUT.as_secs()),
    };
    let denied = || Ok(CtlResponse::Error { message: "no autorizado: hace falta ser administrador".into() });
    let reply = match (req, caller.as_deref()) {
        (CtlRequest::Authenticate { user, service, timeout_s, origin, require }, None) => {
            return authenticate(&st, &mut fr, user, service, timeout_s, clean_origin(origin), require).await;
        }
        (CtlRequest::Authenticate { .. }, Some(_)) | (CtlRequest::PairStart { .. }, Some(_)) => denied(),
        (CtlRequest::PairStart { user, addr }, None) => pair_start(&st, &user, addr),
        (CtlRequest::Revoke { device_id }, who) => {
            let owner = {
                let db = st.db.lock_ok();
                db::get_device(&db, &device_id)?.map(|d| d.user)
            };
            match (who, owner) {
                (Some(u), Some(o)) if u != o => denied(),
                // R4 (opcional): con REVOKE_ADMIN_ONLY=yes en /etc/mobilelogin/daemon.conf, quitar un móvil exige ser
                // administrador, no basta ser su dueño (un proceso del usuario no puede dejarle sin sudo en modo estricto).
                (Some(_), _) if conf_flag("REVOKE_ADMIN_ONLY") => denied(),
                _ => revoke(&st, &device_id),
            }
        }
        (CtlRequest::Notify { user, service, timeout_s, origin }, None) => notify(&st, &user, &service, timeout_s, origin),
        (CtlRequest::Redeem { token }, None) => redeem(&st, &token),
        (CtlRequest::Cancel { user }, None) => cancel(&st, &user),
        (CtlRequest::WatchTokens, None) => {
            let (tx, mut rx) = mpsc::unbounded_channel();
            st.token_watchers.lock_ok().push(tx);
            while let Some(m) = rx.recv().await {
                send_json(&mut fr, &m).await?;
            }
            return Ok(());
        }
        (CtlRequest::Notify { .. } | CtlRequest::Redeem { .. } | CtlRequest::Cancel { .. } | CtlRequest::WatchTokens, Some(_)) => {
            denied()
        }
        (CtlRequest::Networks, _) => Ok(CtlResponse::Networks {
            current: current_network(),
            trusted: st.trusted_networks.lock_ok().clone(),
        }),
        (CtlRequest::TrustNetwork { label }, None) => (|| {
            let id = current_network().ok_or_else(|| anyhow!("no se reconoce la red actual (sin router o sin conexión)"))?;
            let label: String = label.chars().filter(|c| !c.is_control()).take(64).collect();
            let list = {
                let mut t = st.trusted_networks.lock_ok();
                if !t.iter().any(|n| n.id == id) {
                    t.push(TrustedNetwork { id: id.clone(), label: label.clone(), added_at: now() });
                }
                t.clone()
            };
            save_networks(&st, &list)?;
            db::audit(&st.db.lock_ok(), "network_trusted", None, None, None, &format!("{label} ({id})"))?;
            Ok(CtlResponse::Networks { current: Some(id), trusted: list })
        })(),
        (CtlRequest::UntrustNetwork { id }, None) => (|| {
            let list = {
                let mut t = st.trusted_networks.lock_ok();
                let before = t.len();
                t.retain(|n| n.id != id);
                ensure!(t.len() < before, "esa red no estaba en la lista");
                t.clone()
            };
            save_networks(&st, &list)?;
            db::audit(&st.db.lock_ok(), "network_untrusted", None, None, None, &id)?;
            Ok(CtlResponse::Networks { current: current_network(), trusted: list })
        })(),
        (CtlRequest::TrustNetwork { .. } | CtlRequest::UntrustNetwork { .. }, Some(_)) => denied(),
        (CtlRequest::Info, _) => Ok(CtlResponse::Info {
            host_id: st.host_id.clone(),
            host_name: st.host_name.clone(),
            tls_pin: st.tls_pin.clone(),
            port: st.listen.port(),
        }),
        (CtlRequest::Devices, who) => {
            let db = st.db.lock_ok();
            db::list_devices(&db).map(|mut devices| {
                if let Some(u) = who {
                    devices.retain(|d| d.user == u);
                }
                let phones = st.phones.lock_ok();
                for d in &mut devices {
                    d.connected = phones.contains_key(&d.id);
                    d.app_status = app_status(st.apk.as_ref().map(|(i, _)| i), d.app_version_code);
                }
                CtlResponse::Devices { devices }
            })
        }
        (CtlRequest::Audit { limit }, who) => {
            let db = st.db.lock_ok();
            let entries = db::list_audit(&db, limit.min(1000));
            match (entries, who) {
                (Ok(mut entries), Some(u)) => {
                    let mine: std::collections::HashSet<String> = db::list_devices(&db)?
                        .into_iter()
                        .filter(|d| d.user == u)
                        .map(|d| d.id)
                        .collect();
                    entries.retain(|e| {
                        e.user.as_deref() == Some(u) || e.device_id.as_ref().is_some_and(|d| mine.contains(d))
                    });
                    Ok(CtlResponse::Audit { entries })
                }
                (r, _) => r.map(|entries| CtlResponse::Audit { entries }),
            }
        }
    };
    let reply = reply.unwrap_or_else(|e| CtlResponse::Error { message: format!("{e:#}") });
    send_json(&mut fr, &reply).await
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let my_uid = unsafe { libc::getuid() };

    let conn = db::open(&args.db).with_context(|| format!("no se pudo abrir {}", args.db.display()))?;
    let host_id = db::host_id(&conn)?;
    let (tls_cfg, tls_pin) = load_or_create_tls(&conn).context("no se pudo preparar TLS")?;
    let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));
    let host_name = args.host_name.unwrap_or_else(|| {
        std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_else(|_| "linux".into())
    });

    let sock = args.socket.unwrap_or_else(|| default_socket(my_uid));
    // Como root, el socket es accesible para todos los usuarios: los permisos se deciden
    // por petición según el uid de quien llama (ver handle_ctl).
    let (dir_mode, sock_mode) = if my_uid == 0 { (0o755, 0o666) } else { (0o700, 0o600) };
    if let Some(dir) = sock.parent() {
        std::fs::create_dir_all(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(dir_mode))?;
    }
    let _ = std::fs::remove_file(&sock);
    let unix = UnixListener::bind(&sock).with_context(|| format!("no se pudo crear {}", sock.display()))?;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(sock_mode))?;
    let tcp = TcpListener::bind(args.listen).await.with_context(|| format!("no se pudo escuchar en {}", args.listen))?;

    let trusted_networks: Vec<TrustedNetwork> = db::meta_get(&conn, "trusted_networks")?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    let st = Arc::new(State {
        db: Mutex::new(conn),
        host_id,
        host_name,
        listen: args.listen,
        advertise: args.advertise.clone(),
        allow_unattested: args.allow_unattested,
        simulate_actions: args.simulate_actions,
        no_revocation_check: args.no_revocation_check,
        rate_limit: args.rate_limit,
        connect_grace: args.connect_grace,
        recent_requests: Mutex::new(HashMap::new()),
        apk: load_apk(&args.apk_dir),
        tls_pin,
        phones: Mutex::new(HashMap::new()),
        waiters: Mutex::new(HashMap::new()),
        token_watchers: Mutex::new(Vec::new()),
        actions: Mutex::new(HashMap::new()),
        deadlines: Mutex::new(Deadlines::default()),
        origins: Mutex::new(HashMap::new()),
        trusted_networks: Mutex::new(trusted_networks),
        next_conn: AtomicU64::new(1),
        my_uid,
    });
    {
        let db = st.db.lock_ok();
        db::audit(&db, "daemon_started", None, None, None, &args.listen.to_string())?;
    }
    eprintln!(
        "mobilelogind: equipo «{}» ({}); móviles en {} (TLS 1.3, huella {}); control en {}",
        st.host_name,
        st.host_id,
        args.listen,
        st.tls_pin,
        sock.display()
    );

    // Límite de conexiones simultáneas: una avalancha desde la red no puede agotar los
    // descriptores del proceso (las de control, que usa PAM, tienen su propio cupo).
    let phone_slots = Arc::new(tokio::sync::Semaphore::new(MAX_PHONE_CONNS));
    let ctl_limits = CtlLimits::new(MAX_CTL_PRIVILEGED, MAX_CTL_UNPRIVILEGED, MAX_CTL_PER_UID);
    let st_tcp = st.clone();
    tokio::spawn(async move {
        loop {
            match tcp.accept().await {
                Ok((s, peer)) => {
                    if !network_allowed(&st_tcp) {
                        log_limited(&format!("móvil {peer}: el PC no está en una red de confianza; se descarta"));
                        continue;
                    }
                    let Ok(slot) = phone_slots.clone().try_acquire_owned() else {
                        log_limited(&format!("demasiadas conexiones de móviles; se descarta {peer}"));
                        continue; // se cierra al soltarla
                    };
                    let st = st_tcp.clone();
                    let acceptor = acceptor.clone();
                    tokio::spawn(async move {
                        let _slot = slot;
                        // Sin TLS no hay conversación: un cliente en claro se descarta aquí.
                        let tls = match tokio::time::timeout(Duration::from_secs(15), acceptor.accept(s)).await {
                            Ok(Ok(t)) => t,
                            Ok(Err(e)) => return log_limited(&format!("móvil {peer}: TLS rechazado: {e}")),
                            Err(_) => return log_limited(&format!("móvil {peer}: TLS sin completar a tiempo")),
                        };
                        if let Err(e) = handle_phone(st, tls, peer).await {
                            log_limited(&format!("móvil {peer}: {e:#}"));
                        }
                    });
                }
                Err(e) => {
                    // Sin pausa este bucle giraría sin parar (p. ej., sin descriptores libres).
                    log_limited(&format!("error aceptando móvil: {e}"));
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    });

    // Mantenimiento: limpieza periódica de datos antiguos.
    let st_maint = st.clone();
    tokio::spawn(async move {
        loop {
            {
                let db = st_maint.db.lock_ok();
                match db::prune(&db) {
                    Ok(n) if n > 0 => eprintln!("mantenimiento: {n} registros antiguos eliminados"),
                    Ok(_) => {}
                    Err(e) => eprintln!("mantenimiento: {e:#}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });

    // Revocación posterior: Google puede revocar la atestación de un móvil ya vinculado. Se vuelve a mirar cada 24 h
    // (la primera a los 10 minutos de arrancar) y, si lo está, se anota en el registro (aviso en el PC; no se quita el móvil solo).
    let st_rev = st.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(600)).await;
        loop {
            let st2 = st_rev.clone();
            let _ = tokio::task::spawn_blocking(move || recheck_revocations(&st2)).await;
            tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        }
    });

    loop {
        tokio::select! {
            r = unix.accept() => match r {
                Ok((s, _)) => {
                    // El uid lo da el kernel (SO_PEERCRED), no el cliente.
                    let Ok(uid) = s.peer_cred().map(|c| c.uid()) else { continue };
                    let Some(slot) = ctl_limits.try_admit(uid, uid == 0 || uid == st.my_uid) else {
                        log_limited(&format!("demasiadas conexiones de control del uid {uid}; se descarta una"));
                        continue;
                    };
                    let st = st.clone();
                    tokio::spawn(async move {
                        let _slot = slot;
                        if let Err(e) = handle_ctl(st, s).await {
                            log_limited(&format!("control: {e:#}"));
                        }
                    });
                }
                Err(e) => {
                    log_limited(&format!("error aceptando control: {e}"));
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    let _ = std::fs::remove_file(&sock);
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn lectura_de_daemon_conf() {
        let t = "# comentario\nREVOKE_ADMIN_ONLY=yes\nOTRA = no\n";
        assert!(super::conf_flag_in(t, "REVOKE_ADMIN_ONLY"));
        assert!(!super::conf_flag_in(t, "OTRA"));
        assert!(!super::conf_flag_in("#REVOKE_ADMIN_ONLY=yes", "REVOKE_ADMIN_ONLY"));
        assert!(!super::conf_flag_in("REVOKE_ADMIN_ONLY=nope", "REVOKE_ADMIN_ONLY"));
        assert!(!super::conf_flag_in("", "REVOKE_ADMIN_ONLY"));
    }

    #[test]
    fn estado_de_la_app_del_movil() {
        let apk = |min| ApkInfo {
            version_name: "0.4.0".into(),
            version_code: 40,
            sha256: String::new(),
            signer_sha256: None,
            min_app_version_code: min,
        };
        assert_eq!(super::app_status(Some(&apk(None)), Some(40)).as_deref(), Some("ok"));
        assert_eq!(super::app_status(Some(&apk(None)), Some(50)).as_deref(), Some("ok"));
        assert_eq!(super::app_status(Some(&apk(None)), Some(30)).as_deref(), Some("disponible"));
        assert_eq!(super::app_status(Some(&apk(Some(35))), Some(30)).as_deref(), Some("necesaria"));
        assert_eq!(super::app_status(Some(&apk(Some(35))), Some(36)).as_deref(), Some("disponible"));
        assert_eq!(super::app_status(None, Some(30)), None);
        assert_eq!(super::app_status(Some(&apk(None)), None), None);
    }

    #[test]
    fn nombres_de_usuario_admitidos() {
        for ok in ["jose", "ana.perez", "a_b-c", "ana@empresa.com", "PC01$"] {
            assert!(super::valid_user_name(ok), "{ok}");
        }
        for mal in ["", "a b", "a\"b", "a\\b", "a/b", &"x".repeat(65)] {
            assert!(!super::valid_user_name(mal), "{mal}");
        }
    }
    use super::*;

    #[test]
    fn un_usuario_no_agota_el_cupo_de_root() {
        let l = CtlLimits::new(2, 3, 2);
        // El uid 1000 solo consigue su tope por usuario…
        let a: Vec<_> = (0..5).filter_map(|_| l.try_admit(1000, false)).collect();
        assert_eq!(a.len(), 2);
        // …otro usuario usa lo que queda del cupo compartido…
        let b: Vec<_> = (0..5).filter_map(|_| l.try_admit(1001, false)).collect();
        assert_eq!(b.len(), 1);
        assert!(l.try_admit(1002, false).is_none());
        // …y root (PAM) sigue teniendo su cupo propio.
        let r1 = l.try_admit(0, true);
        let r2 = l.try_admit(0, true);
        assert!(r1.is_some() && r2.is_some());
        assert!(l.try_admit(0, true).is_none());
    }

    #[test]
    fn los_plazos_monotonos_no_se_alargan_con_el_reloj_de_pared() {
        let mut d = Deadlines::default();
        let t0 = Instant::now();
        d.track("a", 10, t0);
        assert!(!d.expired("a", t0 + Duration::from_secs(9)));
        assert!(d.expired("a", t0 + Duration::from_secs(11)), "vence con el reloj monótono");
        assert!(!d.expired("desconocida", t0 + Duration::from_secs(1000)), "sin plazo registrado no decide");
        d.forget("a");
        assert!(!d.expired("a", t0 + Duration::from_secs(11)));
        // Se limpian los vencidos hace más de un minuto.
        d.track("b", 5, t0);
        d.track("c", 5, t0 + Duration::from_secs(120));
        assert!(!d.0.contains_key("b"));
    }

    #[test]
    fn los_fallos_sin_autenticar_tienen_tope_por_minuto() {
        let mut l = FailLimiter { minute: 0, count: 0, dropped: 0 };
        let t = 6000; // minuto 100
        let admitidos = (0..1000).filter(|_| l.admit(t).0).count();
        assert_eq!(admitidos, MAX_FAILED_AUDIT_PER_MIN as usize);
        // Al minuto siguiente se admite de nuevo y se informa de los omitidos una sola vez.
        assert_eq!(l.admit(t + 60), (true, 1000 - MAX_FAILED_AUDIT_PER_MIN));
        assert_eq!(l.admit(t + 61), (true, 0));
    }

    #[test]
    fn las_plazas_se_liberan_al_cerrar() {
        let l = CtlLimits::new(1, 2, 1);
        let p = l.try_admit(1000, false).unwrap();
        assert!(l.try_admit(1000, false).is_none());
        drop(p);
        assert!(l.try_admit(1000, false).is_some());
        assert!(l.per_uid.lock_ok().is_empty(), "el contador se borra al liberar");
        let r = l.try_admit(0, true).unwrap();
        assert!(l.try_admit(0, true).is_none());
        drop(r);
        assert!(l.try_admit(0, true).is_some());
    }
}
