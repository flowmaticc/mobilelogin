// SPDX-License-Identifier: Apache-2.0
//! Protocolo de MobileLogin.
//!
//! Todo lo que se firma se codifica de forma canónica: una etiqueta de dominio fija
//! seguida de campos con prefijo de longitud. El PC nunca verifica una firma sobre
//! datos que envía el móvil: reconstruye el mensaje desde su propia base de datos.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
use p256::ecdsa::{
    signature::{Signer, Verifier},
    Signature, SigningKey, VerifyingKey,
};
use p256::pkcs8::{DecodePublicKey, EncodePublicKey};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const PROTOCOL_VERSION: u32 = 1;
/// Protocolo más antiguo que este PC todavía admite (N-1). Un móvil que hable uno entre este y
/// `PROTOCOL_VERSION` puede vincularse y conectar. Subir `PROTOCOL_VERSION` sin bajar esto solo
/// cuando el protocolo anterior siga funcionando; retirar uno exige aviso y plazo (docs/propuestas.md, apartado 8).
pub const MIN_PROTOCOL_VERSION: u32 = 1;

/// ¿Admite este PC el protocolo `v`?
pub fn protocol_supported(v: u32) -> bool {
    (MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&v)
}
/// Tamaño máximo de una línea JSON en cualquier conexión.
pub const MAX_LINE: usize = 64 * 1024;
/// Validez de un código de emparejamiento, en segundos.
pub const PAIRING_TTL: i64 = 300;

const TAG_AUTH: &[u8] = b"MOBILELOGIN-AUTH-V1\0";
const TAG_CONN: &[u8] = b"MOBILELOGIN-CONN-V1\0";
const TAG_PAIR: &[u8] = b"MOBILELOGIN-PAIR-V1\0";
const TAG_ACTION: &[u8] = b"MOBILELOGIN-ACTION-V1\0";

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

/// Segundos desde la época Unix.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn random_bytes(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    b
}

/// Clave P-256 nueva con el generador del sistema (para el simulador y las pruebas: en el
/// móvil real las claves las crea Android Keystore).
pub fn random_signing_key() -> SigningKey {
    loop {
        // Casi todos los valores de 32 bytes son claves válidas; los demás se descartan.
        if let Ok(k) = SigningKey::from_slice(&random_bytes(32)) {
            return k;
        }
    }
}

pub fn random_hex(n: usize) -> String {
    hex::encode(random_bytes(n))
}

/// Decodifica base64url sin relleno (por ejemplo, el nonce del servidor).
pub fn unb64(s: &str) -> Result<Vec<u8>> {
    B64.decode(s).map_err(|_| anyhow!("base64 no válido"))
}

pub fn random_b64(n: usize) -> String {
    B64.encode(random_bytes(n))
}

pub fn sha256_bytes_hex(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// Protocolo ALPN del canal TLS móvil ↔ PC.
pub const ALPN: &[u8] = b"mobilelogin/1";
/// Nombre de servidor TLS fijo: la identidad del PC la da el certificado fijado, no un DNS.
pub const TLS_SERVER_NAME: &str = "mobilelogin";

/// Huella del certificado TLS del PC (SHA-256 del DER, en hexadecimal).
/// Viaja en el QR y el móvil solo acepta un PC que presente ese certificado.
pub fn cert_pin(cert_der: &[u8]) -> String {
    hex::encode(Sha256::digest(cert_der))
}

/// Socket de control por defecto: `/run/mobilelogin` para root y el directorio de
/// ejecución del usuario en los demás casos (prototipo sin privilegios).
pub fn default_socket(uid: u32) -> PathBuf {
    if uid == 0 {
        return PathBuf::from(SYSTEM_SOCKET);
    }
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/mobilelogin-{uid}")));
    base.join("mobilelogin").join("ctl.sock")
}

/// Socket del servicio del sistema.
pub const SYSTEM_SOCKET: &str = "/run/mobilelogin/ctl.sock";

/// Socket que usan los clientes: el del sistema si existe; si no, el del usuario.
pub fn client_socket(uid: u32) -> PathBuf {
    if Path::new(SYSTEM_SOCKET).exists() {
        return PathBuf::from(SYSTEM_SOCKET);
    }
    let p = default_socket(uid);
    // El socket del usuario puede estar en /tmp (sin XDG_RUNTIME_DIR): si su carpeta ya existe y es de OTRO usuario,
    // alguien la preparó para hacerse pasar por el servicio; no se usa (C2 de docs/analisis/instalacion-y-resto.md).
    if let Some(dir) = p.parent() {
        use std::os::unix::fs::MetadataExt;
        if std::fs::metadata(dir).is_ok_and(|m| m.uid() != uid) {
            return PathBuf::from("/nonexistent/mobilelogin-carpeta-de-otro-usuario");
        }
    }
    p
}

fn put(buf: &mut Vec<u8>, field: &[u8]) {
    buf.extend_from_slice(&(field.len() as u32).to_be_bytes());
    buf.extend_from_slice(field);
}

// ---------------------------------------------------------------------------
// Claves y firmas (ECDSA P-256 con SHA-256, igual que SHA256withECDSA en Android)
// ---------------------------------------------------------------------------

/// Acepta la clave pública como SubjectPublicKeyInfo DER (lo que entrega Android)
/// o como punto SEC1, en base64url sin relleno.
pub fn parse_public_key(b64: &str) -> Result<VerifyingKey> {
    let raw = B64.decode(b64).map_err(|_| anyhow!("clave pública mal codificada"))?;
    if let Ok(k) = VerifyingKey::from_public_key_der(&raw) {
        return Ok(k);
    }
    VerifyingKey::from_sec1_bytes(&raw).map_err(|_| anyhow!("clave pública P-256 no válida"))
}

/// Verifica una firma ECDSA P-256 (DER o r‖s de 64 bytes) sobre `msg`.
pub fn verify(pubkey_b64: &str, msg: &[u8], sig_b64: &str) -> Result<()> {
    let key = parse_public_key(pubkey_b64)?;
    let raw = B64.decode(sig_b64).map_err(|_| anyhow!("firma mal codificada"))?;
    let sig = Signature::from_der(&raw)
        .or_else(|_| Signature::from_slice(&raw))
        .map_err(|_| anyhow!("formato de firma no válido"))?;
    key.verify(msg, &sig).map_err(|_| anyhow!("la firma no corresponde"))
}

/// Firma DER en base64url. Solo la usa el móvil simulado: en Android firma Keystore.
pub fn sign(key: &SigningKey, msg: &[u8]) -> String {
    let sig: Signature = key.sign(msg);
    B64.encode(sig.to_der().as_bytes())
}

pub fn public_key_b64(key: &SigningKey) -> String {
    let der = key
        .verifying_key()
        .to_public_key_der()
        .expect("una clave P-256 siempre se puede codificar");
    B64.encode(der.as_bytes())
}

// ---------------------------------------------------------------------------
// Mensajes firmados
// ---------------------------------------------------------------------------

/// Desafío de autenticación. Todos los campos entran en la firma.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthChallenge {
    pub request_id: String,
    pub nonce: String,
    pub host_id: String,
    pub user: String,
    pub service: String,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    Deny,
}

impl AuthChallenge {
    fn body(&self) -> Vec<u8> {
        let mut m = TAG_AUTH.to_vec();
        put(&mut m, self.request_id.as_bytes());
        put(&mut m, self.nonce.as_bytes());
        put(&mut m, self.host_id.as_bytes());
        put(&mut m, self.user.as_bytes());
        put(&mut m, self.service.as_bytes());
        m.extend_from_slice(&self.created_at.to_be_bytes());
        m.extend_from_slice(&self.expires_at.to_be_bytes());
        m
    }

    /// Bytes exactos que firma el móvil: el desafío más la decisión.
    pub fn signed_message(&self, decision: Decision) -> Vec<u8> {
        let mut m = self.body();
        m.push(match decision {
            Decision::Approve => 1,
            Decision::Deny => 2,
        });
        m
    }

    /// Código de 6 cifras que se muestra en la pantalla del PC y en el móvil,
    /// para que el usuario compruebe que aprueba la solicitud correcta.
    pub fn display_code(&self) -> String {
        let h = Sha256::digest(self.body());
        let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000;
        format!("{n:06}")
    }
}

/// Lo que firma la clave de conexión (sin biometría) para abrir una sesión.
pub fn conn_message(host_id: &str, server_nonce: &str) -> Vec<u8> {
    let mut m = TAG_CONN.to_vec();
    put(&mut m, host_id.as_bytes());
    put(&mut m, server_nonce.as_bytes());
    m
}

/// Acción sobre el PC que se pide desde el móvil. Cada una exige la huella: el móvil
/// firma un reto de un solo uso con la clave de autorización.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PcAction {
    /// Bloquear la pantalla de las sesiones del usuario del móvil.
    Lock,
    /// Cerrar las sesiones del usuario del móvil.
    Logout,
    /// Reiniciar el equipo (solo si el usuario es administrador).
    Reboot,
    /// Apagar el equipo (solo si el usuario es administrador).
    Poweroff,
    /// Quitar este móvil del PC.
    Unpair,
}

impl PcAction {
    pub fn as_str(self) -> &'static str {
        match self {
            PcAction::Lock => "lock",
            PcAction::Logout => "logout",
            PcAction::Reboot => "reboot",
            PcAction::Poweroff => "poweroff",
            PcAction::Unpair => "unpair",
        }
    }

    /// Afecta a todo el equipo (no solo a las sesiones del usuario).
    pub fn needs_admin(self) -> bool {
        matches!(self, PcAction::Reboot | PcAction::Poweroff)
    }
}

/// Reto de una acción: lo crea el PC, el móvil firma `signed_message()` y el PC lo
/// reconstruye desde su copia (nunca desde lo que diga el móvil).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActionChallenge {
    pub action_id: String,
    pub action: PcAction,
    pub nonce: String,
    pub host_id: String,
    pub device_id: String,
    pub user: String,
    pub expires_at: i64,
}

impl ActionChallenge {
    pub fn signed_message(&self) -> Vec<u8> {
        let mut m = TAG_ACTION.to_vec();
        put(&mut m, self.action_id.as_bytes());
        put(&mut m, self.action.as_str().as_bytes());
        put(&mut m, self.nonce.as_bytes());
        put(&mut m, self.host_id.as_bytes());
        put(&mut m, self.device_id.as_bytes());
        put(&mut m, self.user.as_bytes());
        m.extend_from_slice(&self.expires_at.to_be_bytes());
        m
    }
}

/// Lo que firman ambas claves del móvil al emparejarse.
pub fn pair_message(
    host_id: &str,
    server_nonce: &str,
    secret: &str,
    auth_pubkey: &str,
    conn_pubkey: &str,
) -> Vec<u8> {
    let mut m = TAG_PAIR.to_vec();
    put(&mut m, host_id.as_bytes());
    put(&mut m, server_nonce.as_bytes());
    put(&mut m, secret.as_bytes());
    put(&mut m, auth_pubkey.as_bytes());
    put(&mut m, conn_pubkey.as_bytes());
    m
}

// ---------------------------------------------------------------------------
// Mensajes de red (JSON, una línea por mensaje)
// ---------------------------------------------------------------------------

/// Contenido del QR de emparejamiento.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairingPayload {
    pub v: u32,
    pub host_id: String,
    pub host_name: String,
    pub addr: String,
    pub port: u16,
    pub secret: String,
    /// Huella del certificado TLS del PC (ver `cert_pin`).
    pub tls_pin: String,
}

/// Prefijo del enlace de emparejamiento. La cámara del móvil abre la app con él.
pub const PAIRING_URI_PREFIX: &str = "mobilelogin://pair?d=";

impl PairingPayload {
    /// Enlace que va en el QR: `mobilelogin://pair?d=<JSON en base64url>`.
    pub fn to_uri(&self) -> String {
        let json = serde_json::to_string(self).expect("el contenido del QR siempre se serializa");
        format!("{PAIRING_URI_PREFIX}{}", B64.encode(json))
    }

    /// Acepta el enlace del QR o el JSON directamente.
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim();
        let json = match s.strip_prefix(PAIRING_URI_PREFIX) {
            Some(d) => String::from_utf8(B64.decode(d).map_err(|_| anyhow!("enlace mal codificado"))?)?,
            None => s.to_string(),
        };
        serde_json::from_str(&json).map_err(|_| anyhow!("contenido del QR no válido"))
    }
}

/// PC → móvil.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPhone {
    ServerHello { v: u32, host_id: String, host_name: String, nonce: String },
    Paired { device_id: String, user: String },
    LoggedIn { device_id: String, user: String },
    /// `expires_in`: segundos que le quedan a la solicitud según el reloj del PC al enviarla. El
    /// móvil cuenta ese plazo con SU reloj desde que la recibe (no depende de que ambos relojes
    /// coincidan). Los móviles antiguos lo ignoran; sin él, el móvil usa la duración del desafío.
    AuthRequest {
        challenge: AuthChallenge,
        host_name: String,
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_in: Option<i64>,
        /// De dónde viene el intento (p. ej. la IP de quien intenta entrar por SSH). Solo se muestra; no
        /// forma parte de lo que firma el móvil. Los móviles antiguos lo ignoran.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
    },
    DecisionResult { request_id: String, accepted: bool, reason: String },
    /// Aviso para el usuario que el PC quiere enseñar en el móvil (p. ej. «se ha vinculado otro móvil»).
    /// Los móviles antiguos lo ignoran.
    Notice { message: String },
    /// Respuesta al latido del móvil.
    Pong,
    /// La solicitud ya no hace falta (por ejemplo, se entró con la contraseña).
    Cancel { request_id: String },
    /// El PC trae una versión de la app más nueva que la del móvil.
    UpdateAvailable {
        version_name: String,
        version_code: i64,
        size: u64,
        sha256: String,
        /// La app actual ya no puede aprobar: hay que actualizar (las apps antiguas ignoran este campo).
        #[serde(default)]
        required: bool,
    },
    /// Trozo de la APK (base64url). `last` marca el final.
    UpdateChunk { offset: u64, data: String, last: bool },
    Error { message: String },
    /// Reto para una acción pedida por el móvil: hay que firmarlo con la huella.
    ActionChallenge { challenge: ActionChallenge },
    /// Resultado de una acción (o motivo del rechazo).
    ActionResult { action_id: String, ok: bool, message: String },
    /// Actividad reciente de este móvil y de su usuario en el PC.
    Activity { entries: Vec<AuditEntry> },
}

/// Móvil → PC.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPhone {
    Pair {
        v: u32,
        secret: String,
        device_name: String,
        /// Clave que exige biometría en cada firma: solo firma decisiones.
        auth_pubkey: String,
        /// Clave sin biometría: solo abre la sesión con el PC.
        conn_pubkey: String,
        attestation: Option<String>,
        conn_proof: String,
        auth_proof: String,
        /// Cadenas de atestación de Android Keystore (DER en base64url, hoja primero).
        #[serde(default)]
        auth_attestation: Option<Vec<String>>,
        #[serde(default)]
        conn_attestation: Option<Vec<String>>,
    },
    Login {
        device_id: String,
        proof: String,
        /// Versión de la app del móvil (para ofrecerle la actualización que trae el PC).
        #[serde(default)]
        app_version_code: Option<i64>,
        #[serde(default)]
        app_version_name: Option<String>,
    },
    /// El móvil pide la APK nueva que trae el PC.
    GetUpdate,
    /// El móvil pregunta si el PC trae una app más nueva que la suya (`app_version_code`). Si la trae, el PC
    /// responde con `UpdateAvailable`; si no, no responde nada.
    CheckUpdate { app_version_code: i64 },
    Decision { request_id: String, decision: Decision, signature: String },
    /// Latido: el móvil comprueba que la conexión sigue viva.
    Ping,
    /// Pide hacer algo en el PC; el PC responde con un reto (ActionChallenge).
    ActionRequest { action: PcAction },
    /// Firma del reto con la clave de autorización (huella).
    ActionConfirm { action_id: String, signature: String },
    /// Pide la actividad reciente de este móvil en el PC.
    GetActivity,
    /// «No he sido yo»: el usuario rechazó una solicitud que él no inició. Se envía además del rechazo
    /// normal y solo sirve para dejarlo anotado en el PC (un PC antiguo lo ignora).
    Report { request_id: String },
    /// Cualquier tipo de mensaje que esta versión no conoce (un móvil más nuevo). Se ignora sin
    /// cerrar la conexión: compatibilidad N y N-1.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Approved,
    Denied,
    Expired,
    NoDevice,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub user: String,
    pub attestation: String,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
    /// Versión de la app del móvil la última vez que se conectó.
    #[serde(default)]
    pub app_version: Option<String>,
    /// Código de versión de la app la última vez que se conectó (Android).
    #[serde(default)]
    pub app_version_code: Option<i64>,
    /// Estado de la app frente a la que trae este PC: `ok`, `disponible` (hay una más nueva) o `necesaria` (esta
    /// ya no puede aprobar). Vacío si no se sabe.
    #[serde(default)]
    pub app_status: Option<String>,
    /// El móvil está conectado ahora mismo (puede aprobar al momento).
    #[serde(default)]
    pub connected: bool,
}

/// Datos de la APK que acompaña al paquete del PC (`apk.json`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApkInfo {
    pub version_name: String,
    pub version_code: i64,
    pub sha256: String,
    /// SHA-256 del certificado con que se firman las versiones publicadas de la app.
    #[serde(default)]
    pub signer_sha256: Option<String>,
    /// Versión de la app por debajo de la cual el móvil NO puede aprobar (sí puede actualizarse). Solo
    /// se pone por un protocolo ya retirado o un fallo grave; lo declara el paquete firmado, no un servidor.
    #[serde(default)]
    pub min_app_version_code: Option<i64>,
}

/// Origen de un intento (dirección IP o nombre de equipo) apto para mostrar: solo letras, cifras y `.:-_%`,
/// hasta 64 caracteres. Cualquier otra cosa se descarta (lo envía el módulo PAM, no un móvil, pero el
/// texto acaba en una pantalla y no debe poder llevar nada raro).
pub fn clean_origin(o: Option<String>) -> Option<String> {
    o.filter(|s| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || ".:-_%".contains(c)))
}

/// Codifica en base64url (trozos de la APK).
pub fn b64(data: &[u8]) -> String {
    B64.encode(data)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEntry {
    pub ts: i64,
    pub event: String,
    pub user: Option<String>,
    pub device_id: Option<String>,
    pub request_id: Option<String>,
    pub detail: Option<String>,
}

/// Herramienta de administración (y más adelante el módulo PAM) → servicio.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum CtlRequest {
    PairStart { user: String, addr: Option<String> },
    Devices,
    Revoke { device_id: String },
    /// `origin`: de dónde viene el intento (IP del cliente SSH, `PAM_RHOST`); solo para mostrarlo al usuario.
    Authenticate {
        user: String,
        service: String,
        timeout_s: u64,
        #[serde(default)]
        origin: Option<String>,
        /// «Contraseña y móvil»: sin móvil no se entra. El PC espera unos segundos a que un móvil
        /// vinculado, pero aún no conectado, reconecte (U4) antes de dar la solicitud por perdida.
        #[serde(default)]
        require: bool,
    },
    Audit { limit: u32 },
    /// Datos públicos del equipo (para anunciarlo en la red local).
    Info,
    /// Pide la aprobación al móvil SIN esperar (login de GDM en paralelo con la contraseña).
    /// Si el móvil aprueba, el servicio emite un token de un solo uso a los observadores.
    Notify {
        user: String,
        service: String,
        timeout_s: u64,
        #[serde(default)]
        origin: Option<String>,
    },
    /// Canjea un token de un solo uso (módulo PAM en el servicio gdm-ovirtcred).
    Redeem { token: String },
    /// Cancela las solicitudes pendientes de un usuario (ya entró con la contraseña).
    Cancel { user: String },
    /// Conexión permanente que recibe los tokens emitidos (ayudante de D-Bus).
    WatchTokens,
    /// Red actual y redes de confianza (cualquiera puede verlas).
    Networks,
    /// Añade la red actual a las de confianza (root).
    TrustNetwork { label: String },
    /// Quita una red de confianza (root).
    UntrustNetwork { id: String },
}

/// Red en la que el servicio acepta al móvil. Se identifica por la MAC de la puerta de
/// enlace (el router): otra red con el mismo rango de direcciones no cuenta.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustedNetwork {
    pub id: String,
    pub label: String,
    pub added_at: i64,
}

/// Servicio → herramienta de administración.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum CtlResponse {
    Pairing { payload: PairingPayload, expires_in: i64 },
    Devices { devices: Vec<DeviceInfo> },
    Revoked { device_id: String },
    Pending { request_id: String, code: String, devices: usize },
    Result { outcome: Outcome, detail: String },
    Audit { entries: Vec<AuditEntry> },
    Info { host_id: String, host_name: String, tls_pin: String, port: u16 },
    Redeemed { user: String },
    Cancelled { count: usize },
    /// Token de un solo uso emitido tras una aprobación sin bloqueo.
    Token { token: String, user: String },
    /// Red actual (MAC del router, si se sabe) y redes de confianza. Sin redes de confianza,
    /// el móvil se acepta en cualquier red.
    Networks { current: Option<String>, trusted: Vec<TrustedNetwork> },
    Error { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origen_de_la_solicitud() {
        assert_eq!(clean_origin(Some("192.168.1.20".into())), Some("192.168.1.20".into()));
        assert_eq!(clean_origin(Some("fe80::1%eth0".into())), Some("fe80::1%eth0".into()));
        assert_eq!(clean_origin(Some("a b".into())), None);
        assert_eq!(clean_origin(Some("<x>".into())), None);
        assert_eq!(clean_origin(Some("".into())), None);
        assert_eq!(clean_origin(Some("x".repeat(65))), None);
        assert_eq!(clean_origin(None), None);
    }

    #[test]
    fn rango_de_protocolo() {
        assert!(protocol_supported(PROTOCOL_VERSION));
        assert!(protocol_supported(MIN_PROTOCOL_VERSION));
        assert!(!protocol_supported(0));
        assert!(!protocol_supported(PROTOCOL_VERSION + 1));
    }

    #[test]
    fn apk_json_antiguo_sin_version_minima() {
        let i: ApkInfo = serde_json::from_str(r#"{"version_name":"0.3.3","version_code":9,"sha256":"x"}"#).unwrap();
        assert_eq!(i.min_app_version_code, None);
    }

    #[test]
    fn aviso_no_he_sido_yo() {
        let m: FromPhone = serde_json::from_str(r#"{"type":"report","request_id":"abc"}"#).unwrap();
        assert!(matches!(m, FromPhone::Report { request_id } if request_id == "abc"));
    }

    #[test]
    fn mensaje_desconocido_del_movil_no_es_error() {
        // Un móvil más nuevo envía un tipo que este PC no conoce: se lee como Unknown.
        let m: FromPhone = serde_json::from_str(r#"{"type":"funcion_nueva","x":1}"#).unwrap();
        assert!(matches!(m, FromPhone::Unknown));
        // Los tipos conocidos siguen leyéndose igual, y uno conocido mal formado sigue fallando.
        assert!(matches!(serde_json::from_str::<FromPhone>(r#"{"type":"ping"}"#).unwrap(), FromPhone::Ping));
        assert!(matches!(
            serde_json::from_str::<FromPhone>(r#"{"type":"check_update","app_version_code":7}"#).unwrap(),
            FromPhone::CheckUpdate { app_version_code: 7 }
        ));
        assert!(serde_json::from_str::<FromPhone>(r#"{"type":"decision"}"#).is_err());
        assert!(serde_json::from_str::<FromPhone>("no es json").is_err());
    }

    fn challenge() -> AuthChallenge {
        AuthChallenge {
            request_id: random_hex(16),
            nonce: random_b64(32),
            host_id: "host".into(),
            user: "ana".into(),
            service: "gdm-password".into(),
            created_at: 1_000,
            expires_at: 1_060,
        }
    }

    #[test]
    fn firma_valida_se_acepta() {
        let k = random_signing_key();
        let c = challenge();
        let sig = sign(&k, &c.signed_message(Decision::Approve));
        verify(&public_key_b64(&k), &c.signed_message(Decision::Approve), &sig).unwrap();
    }

    #[test]
    fn firma_no_sirve_para_otra_decision_ni_otro_usuario_ni_otra_solicitud() {
        let k = random_signing_key();
        let pk = public_key_b64(&k);
        let c = challenge();
        let sig = sign(&k, &c.signed_message(Decision::Deny));
        assert!(verify(&pk, &c.signed_message(Decision::Approve), &sig).is_err());

        let mut otro_usuario = c.clone();
        otro_usuario.user = "root".into();
        assert!(verify(&pk, &otro_usuario.signed_message(Decision::Deny), &sig).is_err());

        let otra = challenge();
        assert!(verify(&pk, &otra.signed_message(Decision::Deny), &sig).is_err());
    }

    #[test]
    fn firma_de_otra_clave_se_rechaza() {
        let k1 = random_signing_key();
        let k2 = random_signing_key();
        let c = challenge();
        let sig = sign(&k2, &c.signed_message(Decision::Approve));
        assert!(verify(&public_key_b64(&k1), &c.signed_message(Decision::Approve), &sig).is_err());
    }

    #[test]
    fn codigo_estable_y_de_seis_cifras() {
        let c = challenge();
        assert_eq!(c.display_code(), c.display_code());
        assert_eq!(c.display_code().len(), 6);
    }

    #[test]
    fn campos_con_prefijo_de_longitud_no_se_confunden() {
        let a = conn_message("ab", "c");
        let b = conn_message("a", "bc");
        assert_ne!(a, b);
    }

    fn action(a: PcAction) -> ActionChallenge {
        ActionChallenge {
            action_id: "a1".into(),
            action: a,
            nonce: "n".into(),
            host_id: "h".into(),
            device_id: "d".into(),
            user: "jose".into(),
            expires_at: 100,
        }
    }

    #[test]
    fn firma_de_accion_ligada_a_la_accion_y_al_dispositivo() {
        let k = random_signing_key();
        let pk = public_key_b64(&k);
        let c = action(PcAction::Lock);
        let sig = sign(&k, &c.signed_message());
        verify(&pk, &c.signed_message(), &sig).unwrap();
        // La misma firma no sirve para otra acción, otro móvil, otro usuario ni otro reto.
        assert!(verify(&pk, &action(PcAction::Poweroff).signed_message(), &sig).is_err());
        for alt in [
            ActionChallenge { device_id: "x".into(), ..c.clone() },
            ActionChallenge { user: "root".into(), ..c.clone() },
            ActionChallenge { nonce: "m".into(), ..c.clone() },
            ActionChallenge { expires_at: 101, ..c.clone() },
        ] {
            assert!(verify(&pk, &alt.signed_message(), &sig).is_err());
        }
        // Y una firma de aprobación de inicio de sesión no vale como acción (dominios distintos).
        assert_ne!(&c.signed_message()[..TAG_ACTION.len()], TAG_AUTH);
    }
}
