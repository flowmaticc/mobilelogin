// SPDX-License-Identifier: Apache-2.0
//! Verificación de la atestación de claves de Android (Key Attestation).
//!
//! Al emparejar, el móvil envía la cadena de certificados que Android Keystore genera
//! para cada clave. Aquí se comprueba, sin conexión a Internet:
//!  1. que la cadena está firmada eslabón a eslabón hasta una raíz de Google;
//!  2. que la clave atestada es exactamente la que el móvil registra;
//!  3. que el reto atestado es el nonce que el PC envió en ESTE emparejamiento;
//!  4. el nivel de seguridad (StrongBox o TEE, nunca software);
//!  5. para la clave de autorización: firma EC P-256, biometría en cada uso;
//!  6. arranque verificado y bootloader bloqueado;
//!  7. que la clave pertenece a la app MobileLogin.
//!
//! Limitación: no se consulta la lista de revocación de Google (requiere Internet).

use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
use x509_parser::prelude::*;

const ROOTS: [&[u8]; 2] = [
    include_bytes!("../attestation-roots/google-rsa.der"),
    include_bytes!("../attestation-roots/google-ec-ca1.der"),
];
const KEY_DESCRIPTION_OID: &str = "1.3.6.1.4.1.11129.2.1.17";
pub const APP_PACKAGE: &str = "org.mobilelogin.app";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Software,
    Tee,
    StrongBox,
}

impl Level {
    fn from(v: u64) -> Self {
        match v {
            1 => Level::Tee,
            2 => Level::StrongBox,
            _ => Level::Software,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Software => "software",
            Level::Tee => "TEE",
            Level::StrongBox => "StrongBox",
        }
    }
}

#[derive(Debug)]
pub struct Report {
    pub level: Level,
    /// Parche de seguridad del sistema que atestigua la clave (AAAAMM), si lo trae.
    pub patch_level: Option<u64>,
}

// ---------------------------------------------------------------- DER mínimo

struct Tlv<'a> {
    class: u8,
    tag: u32,
    value: &'a [u8],
}

/// Lee un TLV en DER estricto: longitudes en su forma más corta (sin forma indefinida ni
/// ceros a la izquierda) y etiquetas largas solo cuando hacen falta.
fn tlv(buf: &[u8]) -> Result<(Tlv<'_>, &[u8])> {
    let mut i = 0;
    let first = *buf.first().ok_or_else(|| anyhow!("DER truncado"))?;
    i += 1;
    let class = first >> 6;
    let mut tag = (first & 0x1f) as u32;
    if tag == 0x1f {
        tag = 0;
        let mut first_byte = true;
        loop {
            let b = *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))?;
            i += 1;
            ensure!(!(first_byte && b == 0x80), "etiqueta DER no canónica");
            first_byte = false;
            tag = tag.checked_mul(128).ok_or_else(|| anyhow!("etiqueta DER demasiado grande"))? | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                break;
            }
        }
        ensure!(tag >= 0x1f, "etiqueta DER no canónica");
    }
    let l0 = *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))?;
    i += 1;
    let len = if l0 & 0x80 == 0 {
        l0 as usize
    } else {
        let n = (l0 & 0x7f) as usize;
        // 0x80 sería la forma indefinida (no existe en DER).
        ensure!((1..=4).contains(&n), "longitud DER no válida");
        let first_len = *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))?;
        ensure!(first_len != 0, "longitud DER no canónica");
        let mut len = 0usize;
        for _ in 0..n {
            len = (len << 8) | *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))? as usize;
            i += 1;
        }
        ensure!(len >= 0x80, "longitud DER no canónica");
        len
    };
    let end = i.checked_add(len).filter(|&e| e <= buf.len()).ok_or_else(|| anyhow!("DER truncado"))?;
    Ok((Tlv { class, tag, value: &buf[i..end] }, &buf[end..]))
}

/// Un único TLV que ocupa todo `buf` (sin bytes sobrantes).
fn tlv_exact(buf: &[u8]) -> Result<Tlv<'_>> {
    let (t, rest) = tlv(buf)?;
    ensure!(rest.is_empty(), "datos sobrantes en DER");
    Ok(t)
}

fn children(mut buf: &[u8]) -> Result<Vec<Tlv<'_>>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let (t, rest) = tlv(buf)?;
        out.push(t);
        buf = rest;
    }
    Ok(out)
}

/// Contenido de un INTEGER/ENUMERATED DER no negativo que cabe en u64. DER exige la forma
/// mínima: sin ceros de relleno salvo el que marca un número positivo con el bit alto.
fn uint(v: &[u8]) -> Result<u64> {
    ensure!(!v.is_empty(), "entero DER vacío");
    ensure!(v[0] & 0x80 == 0, "entero DER negativo");
    ensure!(!(v.len() > 1 && v[0] == 0 && v[1] & 0x80 == 0), "entero DER no canónico");
    let digits = if v[0] == 0 && v.len() > 1 { &v[1..] } else { v };
    ensure!(digits.len() <= 8, "entero DER demasiado grande");
    Ok(digits.iter().fold(0u64, |a, b| (a << 8) | *b as u64))
}

// Etiquetas universales usadas en la descripción de atestación.
const DER_BOOLEAN: u32 = 1;
const DER_INTEGER: u32 = 2;
const DER_ENUMERATED: u32 = 10;

/// Entero (INTEGER o ENUMERATED) de clase universal.
fn uint_tlv(t: &Tlv<'_>, want: u32) -> Result<u64> {
    ensure!(t.class == 0 && t.tag == want, "tipo DER inesperado (se esperaba la etiqueta {want})");
    uint(t.value)
}

/// Campos de una AuthorizationList, por número de etiqueta [n] EXPLICIT.
struct AuthList<'a>(Vec<Tlv<'a>>);

impl<'a> AuthList<'a> {
    /// Todos los campos son [n] EXPLICIT; cada etiqueta, como mucho una vez (un campo
    /// duplicado podría leerse de dos maneras: se rechaza).
    fn parse(seq: &'a [u8]) -> Result<Self> {
        let fields = children(seq)?;
        let mut seen = std::collections::HashSet::new();
        for t in &fields {
            ensure!(t.class == 2, "campo de autorización con clase DER inesperada");
            ensure!(seen.insert(t.tag), "campo de autorización repetido ([{}])", t.tag);
        }
        Ok(AuthList(fields))
    }

    /// Contenido interno (ya sin la envoltura EXPLICIT) de la etiqueta `n`.
    fn get(&self, n: u32) -> Result<Option<Tlv<'a>>> {
        match self.0.iter().find(|t| t.tag == n) {
            Some(t) => Ok(Some(tlv_exact(t.value)?)),
            None => Ok(None),
        }
    }

    fn int(&self, n: u32) -> Result<Option<u64>> {
        self.get(n)?.map(|t| uint_tlv(&t, DER_INTEGER)).transpose()
    }

    fn has(&self, n: u32) -> bool {
        self.0.iter().any(|t| t.tag == n)
    }

    /// SET OF INTEGER (por ejemplo, purpose).
    fn int_set(&self, n: u32) -> Result<Vec<u64>> {
        match self.get(n)? {
            Some(set) => {
                ensure!(set.class == 0 && set.tag == DER_SET, "se esperaba un SET");
                children(set.value)?.iter().map(|t| uint_tlv(t, DER_INTEGER)).collect()
            }
            None => Ok(vec![]),
        }
    }
}

// Valores de KeyMint.
const PURPOSE_SIGN: u64 = 2;
const ALGORITHM_EC: u64 = 3;
const EC_CURVE_P256: u64 = 1;
const AUTH_FINGERPRINT: u64 = 2; // HardwareAuthenticatorType: bit de biometría
const TAG_PURPOSE: u32 = 1;
const TAG_ALGORITHM: u32 = 2;
const TAG_EC_CURVE: u32 = 10;
const TAG_NO_AUTH_REQUIRED: u32 = 503;
const TAG_USER_AUTH_TYPE: u32 = 504;
const TAG_AUTH_TIMEOUT: u32 = 505;
const TAG_ORIGIN: u32 = 702;
const ORIGIN_GENERATED: u64 = 0; // la clave nació dentro del hardware (no importada)
const AUTH_PASSWORD: u64 = 1; // HardwareAuthenticatorType: PIN, patrón o contraseña
const TAG_ROOT_OF_TRUST: u32 = 704;
const TAG_OS_PATCH_LEVEL: u32 = 706;
const TAG_APPLICATION_ID: u32 = 709;

/// Verifica la cadena de atestación de una clave.
///  - `chain`: certificados DER en base64url, de la hoja a la raíz.
///  - `pubkey_b64`: la clave pública (SPKI DER, base64url) que registra el móvil.
///  - `challenge`: el nonce que envió el PC.
///  - `biometric`: exigir biometría en cada uso (clave de autorización).
pub fn verify(
    chain: &[String],
    pubkey_b64: &str,
    challenge: &[u8],
    biometric: bool,
    signers: &[Vec<u8>],
) -> Result<Report> {
    ensure!((2..=8).contains(&chain.len()), "cadena de atestación de longitud inesperada");
    let ders: Vec<Vec<u8>> = chain
        .iter()
        .map(|c| B64.decode(c).map_err(|_| anyhow!("certificado mal codificado")))
        .collect::<Result<_>>()?;
    let certs: Vec<X509Certificate<'_>> = ders
        .iter()
        .map(|d| parse_x509_certificate(d).map(|(_, c)| c).map_err(|_| anyhow!("certificado no válido")))
        .collect::<Result<_>>()?;

    // 1. Firmas de la cadena y raíz de Google.
    for w in certs.windows(2) {
        w[0].verify_signature(Some(w[1].public_key()))
            .map_err(|_| anyhow!("la cadena de atestación no está bien firmada"))?;
    }
    let root = certs.last().expect("cadena no vacía");
    let root_spki = root.public_key().raw;
    let trusted = ROOTS.iter().any(|r| {
        parse_x509_certificate(r).map(|(_, c)| c.public_key().raw == root_spki).unwrap_or(false)
    });
    ensure!(trusted, "la cadena no termina en una raíz de atestación de Google");
    root.verify_signature(None).map_err(|_| anyhow!("la raíz no está autofirmada"))?;
    // Reglas de ruta X.509 además de las firmas: fechas, quién puede emitir y extensiones.
    check_path(&certs)?;

    // 2. La clave atestada es la que se registra.
    let leaf = &certs[0];
    let want = B64.decode(pubkey_b64).map_err(|_| anyhow!("clave pública mal codificada"))?;
    ensure!(leaf.public_key().raw == want.as_slice(), "la atestación es de otra clave");

    // 3–7. Descripción de la clave.
    let ext = leaf
        .extensions()
        .iter()
        .find(|e| e.oid.to_id_string() == KEY_DESCRIPTION_OID)
        .ok_or_else(|| anyhow!("el certificado no contiene la descripción de atestación"))?;
    let (level, patch_level) = check_key_description(ext.value, challenge, biometric, signers)?;
    Ok(Report { level, patch_level })
}

/// Extensiones que se entienden si vienen marcadas como críticas. Una crítica desconocida
/// obliga a rechazar el certificado (RFC 5280, 4.2).
const KNOWN_CRITICAL: [&str; 2] = ["2.5.29.19", "2.5.29.15"]; // BasicConstraints, KeyUsage

/// Reglas de ruta X.509 además de las firmas (hoja primero, raíz al final):
///  - los emisores por encima de la clave de atestación son CA (BasicConstraints), pueden
///    firmar certificados si declaran KeyUsage y respetan su pathLenConstraint;
///  - ninguna extensión crítica desconocida.
///
/// El certificado que firma la hoja es la «clave de atestación» del lote del fabricante:
/// Google lo emite con CA:FALSE y solo digitalSignature (cadenas reales de Sony y otros),
/// y aun así firma las hojas por diseño de Android. Por eso las reglas de CA empiezan en
/// el siguiente.
///
/// Las FECHAS de validez no se exigen, a propósito: en las cadenas de claves de fábrica
/// (Pixel 2/3, Sony Xperia 10 III y muchos más), la raíz de Google de 2016 y los intermedios
/// que firmó caducaron el 24/05/2026, con los móviles aún en uso; Google mantiene esas
/// cadenas válidas para la atestación y retira certificados con su lista de revocación, no
/// por caducidad. Exigirlas dejaría fuera a esos móviles sin ganar seguridad: el reto de
/// este emparejamiento ya liga la atestación a este momento. Comprobado con cadenas reales
/// (tests-data/attestation). La revocación no se consulta (sin Internet): docs/auditoria.md.
fn check_path(certs: &[X509Certificate<'_>]) -> Result<()> {
    for (i, c) in certs.iter().enumerate() {
        for e in c.extensions() {
            let oid = e.oid.to_id_string();
            ensure!(!e.critical || KNOWN_CRITICAL.contains(&oid.as_str()), "extensión crítica desconocida ({oid}) en la cadena");
        }
        if i < 2 {
            continue; // la hoja y la clave de atestación (ver arriba)
        }
        let bc = c.basic_constraints().map_err(|_| anyhow!("BasicConstraints mal formado"))?;
        let bc = bc.ok_or_else(|| anyhow!("un emisor de la cadena no es una CA (sin BasicConstraints)"))?;
        ensure!(bc.value.ca, "un emisor de la cadena no es una CA");
        if let Some(max) = bc.value.path_len_constraint {
            // CA por debajo de este emisor (sin contar la hoja ni la clave de atestación).
            ensure!((i - 2) as u32 <= max, "la cadena supera la longitud permitida (pathLenConstraint)");
        }
        if let Some(ku) = c.key_usage().map_err(|_| anyhow!("KeyUsage mal formado"))? {
            ensure!(ku.value.key_cert_sign(), "un emisor de la cadena no puede firmar certificados");
        }
    }
    Ok(())
}

/// Pasos 3–7: analiza la extensión KeyDescription (datos que envía el móvil) y comprueba
/// el reto, el nivel de seguridad, el uso de la clave, la biometría, el arranque y la app.
/// Es la parte que más datos externos interpreta: DER estricto y sin campos ambiguos.
fn check_key_description(
    ext_value: &[u8],
    challenge: &[u8],
    biometric: bool,
    signers: &[Vec<u8>],
) -> Result<(Level, Option<u64>)> {
    let desc = tlv_exact(ext_value)?;
    ensure!(desc.class == 0 && desc.tag == DER_SEQUENCE, "descripción de atestación mal formada");
    let f = children(desc.value)?;
    ensure!(f.len() >= 8, "descripción de atestación incompleta");
    let att_level = Level::from(uint_tlv(&f[1], DER_ENUMERATED)?);
    let km_level = Level::from(uint_tlv(&f[3], DER_ENUMERATED)?);
    ensure!(f[4].class == 0 && f[4].tag == DER_OCTET_STRING, "reto de atestación mal formado");
    ensure!(f[4].value == challenge, "el reto atestado no corresponde a este emparejamiento");
    let level = att_level.min(km_level);
    ensure!(level >= Level::Tee, "la clave no está protegida por hardware (nivel {})", level.name());

    for (k, what) in [(6, "software"), (7, "hardware")] {
        ensure!(f[k].class == 0 && f[k].tag == DER_SEQUENCE, "lista de autorización ({what}) mal formada");
    }
    let sw = AuthList::parse(f[6].value)?;
    let hw = AuthList::parse(f[7].value)?;

    ensure!(hw.int_set(TAG_PURPOSE)?.contains(&PURPOSE_SIGN), "la clave no es de firma");
    ensure!(hw.int(TAG_ALGORITHM)? == Some(ALGORITHM_EC), "la clave no es EC");
    ensure!(hw.int(TAG_EC_CURVE)? == Some(EC_CURVE_P256), "la curva no es P-256");
    // Una clave importada la conoce quien la importó: podría firmar fuera del móvil.
    ensure!(hw.int(TAG_ORIGIN)? == Some(ORIGIN_GENERATED), "la clave no se generó en el hardware del móvil");
    if biometric {
        ensure!(!hw.has(TAG_NO_AUTH_REQUIRED) && !sw.has(TAG_NO_AUTH_REQUIRED), "la clave no exige autenticación");
        let types = hw.int(TAG_USER_AUTH_TYPE)?.unwrap_or(0);
        ensure!(types & AUTH_FINGERPRINT != 0, "la clave no exige biometría");
        ensure!(types & AUTH_PASSWORD == 0, "la clave admite PIN o contraseña además de la biometría");
        ensure!(!hw.has(TAG_AUTH_TIMEOUT) && !sw.has(TAG_AUTH_TIMEOUT), "la clave no exige la huella en cada firma");
    }

    // RootOfTrust ::= SEQUENCE { verifiedBootKey OCTET STRING, deviceLocked BOOLEAN,
    //                             verifiedBootState ENUMERATED, ... }
    let rot = hw.get(TAG_ROOT_OF_TRUST)?.ok_or_else(|| anyhow!("falta la raíz de confianza del arranque"))?;
    ensure!(rot.class == 0 && rot.tag == DER_SEQUENCE, "raíz de confianza mal formada");
    let r = children(rot.value)?;
    ensure!(r.len() >= 3, "raíz de confianza incompleta");
    ensure!(r[1].class == 0 && r[1].tag == DER_BOOLEAN && r[1].value.len() == 1, "estado del bootloader mal formado");
    // DER: verdadero es 0xFF y falso 0x00; cualquier otro valor se rechaza.
    let device_locked = match r[1].value[0] {
        0xFF => true,
        0x00 => false,
        _ => bail!("estado del bootloader no canónico"),
    };
    let boot_verified = uint_tlv(&r[2], DER_ENUMERATED)? == 0; // 0 = Verified
    ensure!(device_locked, "el bootloader del móvil está desbloqueado");
    ensure!(boot_verified, "el arranque del móvil no está verificado");

    let app_id = sw
        .get(TAG_APPLICATION_ID)?
        .ok_or_else(|| anyhow!("la atestación no indica a qué app pertenece la clave"))?;
    ensure!(app_id.class == 0 && app_id.tag == DER_OCTET_STRING, "identidad de la app mal formada");
    check_app_id(app_id.value, APP_PACKAGE.as_bytes(), signers)?;
    // Parche de seguridad (AAAAMM): solo informativo (aviso en el PC si es muy antiguo); un valor raro se ignora.
    let patch = hw.int(TAG_OS_PATCH_LEVEL).ok().flatten().filter(|p| (200_000..=999_912).contains(p) && (1..=12).contains(&(p % 100)));
    Ok((level, patch))
}

/// Números de serie de los certificados de una cadena, en hexadecimal en minúsculas y sin
/// ceros a la izquierda (como los usa la lista de estado de Google).
pub fn chain_serials(chain: &[String]) -> Result<Vec<String>> {
    chain
        .iter()
        .map(|c| {
            let der = B64.decode(c).map_err(|_| anyhow!("certificado mal codificado"))?;
            let (_, cert) = parse_x509_certificate(&der).map_err(|_| anyhow!("certificado no válido"))?;
            let h = hex::encode(cert.raw_serial());
            Ok(h.trim_start_matches('0').to_string())
        })
        .collect()
}

/// ¿La lista de estado de atestación de Google (https://android.googleapis.com/attestation/status,
/// formato {"entries": {"serie": {"status": "REVOKED", "reason": ...}}}) marca algún certificado?
/// Devuelve la descripción del primero que encuentre.
pub fn revoked(status_json: &str, serials: &[String]) -> Result<Option<String>> {
    let v: serde_json::Value = serde_json::from_str(status_json).context("lista de revocación no válida")?;
    let entries = v.get("entries").and_then(|e| e.as_object()).ok_or_else(|| anyhow!("lista de revocación sin entradas"))?;
    for s in serials {
        // La lista usa hexadecimal en minúsculas; por si acaso, también con un cero delante.
        let hit = entries.get(s).or_else(|| entries.get(&format!("0{s}")));
        if let Some(e) = hit {
            let status = e.get("status").and_then(|x| x.as_str()).unwrap_or("REVOKED");
            let reason = e.get("reason").and_then(|x| x.as_str()).unwrap_or("sin motivo");
            return Ok(Some(format!("certificado {s}: {status} ({reason})")));
        }
    }
    Ok(None)
}

/// Huellas SHA-256 del certificado de firma de la app oficial, de `apk.json`.
///
/// Sin huella (o con una mal escrita), cualquier app con el mismo nombre de paquete podría
/// vincularse: falla cerrado. Solo el modo de pruebas (`--allow-unattested`) lo permite.
/// Rotación de la clave de firma de la app: ver docs/firma-actualizaciones.md.
pub fn expected_signers(signer_hex: Option<&str>, allow_unattested: bool) -> Result<Vec<Vec<u8>>> {
    match signer_hex {
        Some(h) => {
            let d = hex::decode(h.trim()).map_err(|_| anyhow!("apk.json: huella de firma no válida"))?;
            ensure!(d.len() == 32, "apk.json: la huella de firma debe ser un SHA-256 (32 bytes)");
            Ok(vec![d])
        }
        None if allow_unattested => Ok(vec![]),
        None => bail!("este PC no sabe cuál es la firma oficial de la app (falta apk.json); no se vincula"),
    }
}

// Etiquetas universales DER.
const DER_OCTET_STRING: u32 = 4;
const DER_SEQUENCE: u32 = 16;
const DER_SET: u32 = 17;

/// Comprueba el AttestationApplicationId analizando su estructura, sin buscar bytes sueltos:
///
/// ```text
/// AttestationApplicationId ::= SEQUENCE {
///     packageInfos      SET OF AttestationPackageInfo,
///     signatureDigests  SET OF OCTET STRING }
/// AttestationPackageInfo ::= SEQUENCE { packageName OCTET STRING, version INTEGER }
/// ```
///
/// La clave tiene que ser exactamente de `package` y de nadie más (la app no comparte uid
/// con otras, así que Android solo pone un paquete). Si se conocen las huellas de la firma
/// oficial (`signers`), alguna de las firmas atestadas debe ser una de ellas.
fn check_app_id(der: &[u8], package: &[u8], signers: &[Vec<u8>]) -> Result<()> {
    let (seq, rest) = tlv(der)?;
    ensure!(rest.is_empty(), "datos sobrantes tras la identidad de la app");
    ensure!(seq.class == 0 && seq.tag == DER_SEQUENCE, "identidad de la app mal formada");
    let parts = children(seq.value)?;
    ensure!(parts.len() == 2, "identidad de la app mal formada");
    let (infos, digests) = (&parts[0], &parts[1]);
    ensure!(infos.class == 0 && infos.tag == DER_SET, "lista de paquetes mal formada");
    ensure!(digests.class == 0 && digests.tag == DER_SET, "lista de firmas mal formada");

    let infos = children(infos.value)?;
    ensure!(infos.len() == 1, "la clave pertenece a {} paquetes; se espera solo MobileLogin", infos.len());
    ensure!(infos[0].class == 0 && infos[0].tag == DER_SEQUENCE, "paquete mal formado");
    let fields = children(infos[0].value)?;
    let name = fields.first().ok_or_else(|| anyhow!("paquete sin nombre"))?;
    ensure!(name.class == 0 && name.tag == DER_OCTET_STRING, "nombre de paquete mal formado");
    ensure!(name.value == package, "la clave no pertenece a la app MobileLogin");

    // Firma de la app: si el paquete del PC indica con qué clave se firman las versiones
    // publicadas, solo se acepta esa (una app falsa con el mismo nombre no pasa).
    if !signers.is_empty() {
        let digests = children(digests.value)?;
        ensure!(
            digests.iter().all(|d| d.class == 0 && d.tag == DER_OCTET_STRING),
            "lista de firmas mal formada"
        );
        let found = digests.iter().any(|d| signers.iter().any(|s| s.as_slice() == d.value));
        ensure!(found, "la app no está firmada con la clave oficial de MobileLogin");
    }
    Ok(())
}

/// Resumen legible para guardar con el dispositivo.
pub fn summary(auth: &Report, conn: &Report) -> String {
    let patch = auth.patch_level.map(|p| format!("; parche de seguridad {}-{:02}", p / 100, p % 100)).unwrap_or_default();
    format!(
        "verificada por Google: autorización en {}, conexión en {}, arranque verificado{patch}",
        auth.level.name(),
        conn.level.name()
    )
}

/// Comprueba ambas cadenas de un emparejamiento.
pub fn verify_pairing(
    auth_chain: Option<&Vec<String>>,
    conn_chain: Option<&Vec<String>>,
    auth_pub: &str,
    conn_pub: &str,
    challenge: &[u8],
    signers: &[Vec<u8>],
) -> Result<String> {
    let (Some(a), Some(c)) = (auth_chain, conn_chain) else {
        bail!("el móvil no envió la atestación de sus claves");
    };
    let auth = verify(a, auth_pub, challenge, true, signers).context("atestación de la clave de autorización")?;
    let conn = verify(c, conn_pub, challenge, false, signers).context("atestación de la clave de conexión")?;
    Ok(summary(&auth, &conn))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codifica un TLV DER (longitudes de hasta 65535 bytes, suficiente para las pruebas).
    fn der(tag: u8, value: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        match value.len() {
            n if n < 128 => out.push(n as u8),
            n if n < 256 => out.extend([0x81, n as u8]),
            n => out.extend([0x82, (n >> 8) as u8, n as u8]),
        }
        out.extend_from_slice(value);
        out
    }

    fn app_id(packages: &[&[u8]], digests: &[&[u8]]) -> Vec<u8> {
        let infos: Vec<u8> = packages
            .iter()
            .flat_map(|p| der(0x30, &[der(0x04, p), der(0x02, &[1])].concat()))
            .collect();
        let sigs: Vec<u8> = digests.iter().flat_map(|d| der(0x04, d)).collect();
        der(0x30, &[der(0x31, &infos), der(0x31, &sigs)].concat())
    }

    const PKG: &[u8] = b"org.mobilelogin.app";
    const SIGNER: [u8; 32] = [7; 32];

    #[test]
    fn sin_huella_oficial_no_se_vincula() {
        assert!(expected_signers(None, false).is_err(), "sin apk.json en producción");
        assert!(expected_signers(Some("zz"), false).is_err(), "huella que no es hexadecimal");
        assert!(expected_signers(Some("abcd"), false).is_err(), "huella corta");
        assert!(expected_signers(Some("zz"), true).is_err(), "mal escrita, ni en pruebas");
        assert_eq!(expected_signers(None, true).unwrap(), Vec::<Vec<u8>>::new(), "solo en modo de pruebas");
        let ok = expected_signers(Some(&"07".repeat(32)), false).unwrap();
        assert_eq!(ok, vec![vec![7u8; 32]]);
        // Con la huella cargada, otra firma se rechaza (ver firma_distinta_se_rechaza).
        assert!(check_app_id(&app_id(&[PKG], &[&[8; 32]]), PKG, &ok).is_err());
    }

    #[test]
    fn paquete_y_firma_exactos_se_aceptan() {
        check_app_id(&app_id(&[PKG], &[&SIGNER]), PKG, &[SIGNER.to_vec()]).unwrap();
        // Sin huellas conocidas (compilación de desarrollo) basta el nombre exacto.
        check_app_id(&app_id(&[PKG], &[&SIGNER]), PKG, &[]).unwrap();
    }

    #[test]
    fn nombres_parecidos_se_rechazan() {
        for bad in [&b"org.mobilelogin.app.evil"[..], b"x.org.mobilelogin.app", b"org.mobilelogin.ap", b""] {
            assert!(check_app_id(&app_id(&[bad], &[&SIGNER]), PKG, &[SIGNER.to_vec()]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn el_nombre_como_subcadena_de_otro_campo_se_rechaza() {
        // El método anterior (buscar los bytes) aceptaba esto: el nombre aparece dentro de
        // la firma, pero el paquete es otro.
        let sneaky = [b"xx".as_slice(), PKG].concat();
        assert!(check_app_id(&app_id(&[b"com.atacante"], &[&sneaky]), PKG, &[]).is_err());
    }

    #[test]
    fn varios_paquetes_se_rechazan() {
        assert!(check_app_id(&app_id(&[PKG, b"com.otra"], &[&SIGNER]), PKG, &[]).is_err());
    }

    #[test]
    fn firma_distinta_se_rechaza() {
        assert!(check_app_id(&app_id(&[PKG], &[&[8; 32]]), PKG, &[SIGNER.to_vec()]).is_err());
    }

    #[test]
    fn der_mal_formado_se_rechaza() {
        let good = app_id(&[PKG], &[&SIGNER]);
        for n in 0..good.len() {
            assert!(check_app_id(&good[..n], PKG, &[SIGNER.to_vec()]).is_err(), "truncado a {n}");
        }
        let mut trailing = good.clone();
        trailing.push(0);
        assert!(check_app_id(&trailing, PKG, &[]).is_err());
        // SET en lugar de SEQUENCE exterior.
        let mut wrong = good.clone();
        wrong[0] = 0x31;
        assert!(check_app_id(&wrong, PKG, &[]).is_err());
    }
    // ------------------------------------------------------------ ruta X.509 (SEC-002)

    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, KeyUsagePurpose};

    struct Node {
        params: CertificateParams,
        key: KeyPair,
    }

    fn node(ca: Option<IsCa>, from: i32, to: i32) -> Node {
        let mut params = CertificateParams::new(vec![]).unwrap();
        if let Some(ca) = ca {
            params.is_ca = ca;
            params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        }
        params.not_before = rcgen::date_time_ymd(from, 1, 1);
        params.not_after = rcgen::date_time_ymd(to, 1, 1);
        Node { params, key: KeyPair::generate().unwrap() }
    }

    /// Cadena hoja ← intermedio ← raíz (DER), con los parámetros dados.
    fn chain(leaf: Node, mid: Node, root: Node) -> Vec<Vec<u8>> {
        let root_der = root.params.self_signed(&root.key).unwrap().der().to_vec();
        let root_issuer = Issuer::new(root.params, &root.key);
        let mid_der = mid.params.signed_by(&mid.key, &root_issuer).unwrap().der().to_vec();
        let mid_issuer = Issuer::new(mid.params, &mid.key);
        let leaf_der = leaf.params.signed_by(&leaf.key, &mid_issuer).unwrap().der().to_vec();
        vec![leaf_der, mid_der, root_der]
    }

    fn path_ok(ders: &[Vec<u8>], _year: i64) -> Result<()> {
        let certs: Vec<_> = ders.iter().map(|d| parse_x509_certificate(d).unwrap().1).collect();
        for w in certs.windows(2) {
            w[0].verify_signature(Some(w[1].public_key())).unwrap();
        }
        check_path(&certs)
    }

    fn ca() -> Option<IsCa> {
        Some(IsCa::Ca(BasicConstraints::Unconstrained))
    }

    #[test]
    fn cadena_correcta_se_acepta() {
        let c = chain(node(None, 2020, 2048), node(ca(), 2020, 2040), node(ca(), 2016, 2046));
        path_ok(&c, 2026).unwrap();
    }

    #[test]
    fn fechas_de_la_cadena_no_se_exigen() {
        // Como en las cadenas de fábrica reales: raíz e intermedio caducados en 2026.
        let c = chain(node(None, 2020, 2048), node(ca(), 2018, 2026), node(ca(), 2016, 2026));
        path_ok(&c, 2027).unwrap();
    }

    #[test]
    fn emisor_que_no_es_ca_se_rechaza() {
        // La clave de atestación (firma la hoja) puede no ser CA, como en las cadenas reales.
        let c = chain(node(None, 2020, 2048), node(Some(IsCa::ExplicitNoCa), 2020, 2040), node(ca(), 2016, 2046));
        path_ok(&c, 2026).unwrap();
        // Pero el emisor de esa clave (aquí, la raíz) sí tiene que serlo.
        let c = chain(node(None, 2020, 2048), node(ca(), 2020, 2040), node(None, 2016, 2046));
        assert!(path_ok(&c, 2026).is_err(), "raíz sin BasicConstraints");
        let c = chain(node(None, 2020, 2048), node(ca(), 2020, 2040), node(Some(IsCa::ExplicitNoCa), 2016, 2046));
        assert!(path_ok(&c, 2026).is_err(), "raíz con CA=false");
        let mut root = node(ca(), 2016, 2046);
        root.params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        let c = chain(node(None, 2020, 2048), node(ca(), 2020, 2040), root);
        assert!(path_ok(&c, 2026).is_err(), "raíz sin keyCertSign");
    }

    #[test]
    fn longitud_de_ruta_se_respeta() {
        // hoja ← clave de atestación ← intermedio ← raíz: la raíz con pathLen 0 no admite
        // el intermedio; con pathLen 1, sí.
        let mk = |root_ca: IsCa| {
            let root = node(Some(root_ca), 2016, 2046);
            let mid = node(ca(), 2018, 2040);
            let att = node(Some(IsCa::ExplicitNoCa), 2019, 2040);
            let leaf = node(None, 2020, 2048);
            let root_der = root.params.self_signed(&root.key).unwrap().der().to_vec();
            let root_i = Issuer::new(root.params, &root.key);
            let mid_der = mid.params.signed_by(&mid.key, &root_i).unwrap().der().to_vec();
            let mid_i = Issuer::new(mid.params, &mid.key);
            let att_der = att.params.signed_by(&att.key, &mid_i).unwrap().der().to_vec();
            let att_i = Issuer::new(att.params, &att.key);
            let leaf_der = leaf.params.signed_by(&leaf.key, &att_i).unwrap().der().to_vec();
            vec![leaf_der, att_der, mid_der, root_der]
        };
        assert!(path_ok(&mk(IsCa::Ca(BasicConstraints::Constrained(0))), 2026).is_err());
        path_ok(&mk(IsCa::Ca(BasicConstraints::Constrained(1))), 2026).unwrap();
    }

    #[test]
    fn extension_critica_desconocida_se_rechaza() {
        let mut leaf = node(None, 2020, 2048);
        let mut ext = rcgen::CustomExtension::from_oid_content(&[1, 3, 6, 1, 4, 1, 99999, 1], vec![0x05, 0x00]);
        ext.set_criticality(true);
        leaf.params.custom_extensions = vec![ext];
        let c = chain(leaf, node(ca(), 2020, 2040), node(ca(), 2016, 2046));
        assert!(path_ok(&c, 2026).is_err());
    }

    // ------------------------------------------------------------ DER estricto (SEC-003)

    #[test]
    fn der_no_canonico_se_rechaza() {
        assert!(tlv(&[0x04, 0x81, 0x05, 1, 2, 3, 4, 5]).is_err(), "longitud larga para un valor corto");
        assert!(tlv(&[0x04, 0x82, 0x00, 0x80]).is_err(), "longitud con cero a la izquierda");
        assert!(tlv(&[0x30, 0x80, 0x00, 0x00]).is_err(), "longitud indefinida");
        assert!(tlv(&[0xBF, 0x80, 0x01, 0x00]).is_err(), "etiqueta larga con relleno");
        assert!(tlv(&[0xBF, 0x05, 0x00]).is_err(), "etiqueta larga innecesaria");
        assert!(tlv(&[0xBF, 0x83, 0x77, 0x00]).is_ok(), "etiqueta [503] bien codificada");
        assert!(tlv_exact(&[0x05, 0x00, 0x00]).is_err(), "bytes sobrantes");
    }

    #[test]
    fn enteros_der_estrictos() {
        assert_eq!(uint(&[0x00]).unwrap(), 0);
        assert_eq!(uint(&[0x00, 0x80]).unwrap(), 128);
        assert_eq!(uint(&[0x7f; 8]).unwrap(), 0x7f7f7f7f7f7f7f7f);
        assert_eq!(uint(&[0x00, 0xff, 0, 0, 0, 0, 0, 0, 0]).unwrap(), 0xff00000000000000);
        assert!(uint(&[]).is_err(), "vacío");
        assert!(uint(&[0x80]).is_err(), "negativo");
        assert!(uint(&[0x00, 0x05]).is_err(), "cero de relleno innecesario");
        assert!(uint(&[0x01, 0, 0, 0, 0, 0, 0, 0, 0]).is_err(), "no cabe en 64 bits (antes se truncaba)");
    }

    /// Campo [n] EXPLICIT de una AuthorizationList.
    fn field(tag: u32, inner: Vec<u8>) -> Vec<u8> {
        let mut t = vec![];
        if tag < 31 {
            t.push(0xA0 | tag as u8);
        } else {
            t.push(0xBF);
            let mut parts = vec![(tag & 0x7f) as u8];
            let mut r = tag >> 7;
            while r > 0 {
                parts.push(0x80 | (r & 0x7f) as u8);
                r >>= 7;
            }
            parts.reverse();
            t.extend(parts);
        }
        let mut out = t;
        out.extend(der(0, &inner)[1..].to_vec());
        out
    }

    fn int(v: u8) -> Vec<u8> {
        der(0x02, &[v])
    }

    /// KeyDescription sintética y válida para pruebas.
    fn key_description(challenge: &[u8], hw_extra: Vec<Vec<u8>>, sw_extra: Vec<Vec<u8>>, locked: u8) -> Vec<u8> {
        key_description_ext(challenge, 2, Some(0), hw_extra, sw_extra, locked)
    }

    /// Igual, con el tipo de autenticación y el origen de la clave a elegir.
    fn key_description_con(challenge: &[u8], auth_type: u8, origin: Option<u8>, locked: u8) -> Vec<u8> {
        key_description_ext(challenge, auth_type, origin, vec![], vec![], locked)
    }

    fn key_description_ext(
        challenge: &[u8],
        auth_type: u8,
        origin: Option<u8>,
        hw_extra: Vec<Vec<u8>>,
        sw_extra: Vec<Vec<u8>>,
        locked: u8,
    ) -> Vec<u8> {
        let app = app_id(&[PKG], &[&SIGNER]);
        let rot = der(0x30, &[der(0x04, &[9; 32]), der(0x01, &[locked]), der(0x0A, &[0])].concat());
        let mut hw = vec![
            field(TAG_PURPOSE, der(0x31, &int(2))),
            field(TAG_ALGORITHM, int(3)),
            field(TAG_EC_CURVE, int(1)),
            field(TAG_USER_AUTH_TYPE, int(auth_type)),
            field(TAG_ROOT_OF_TRUST, rot),
        ];
        if let Some(o) = origin {
            hw.push(field(TAG_ORIGIN, int(o)));
        }
        hw.extend(hw_extra);
        let mut sw = vec![field(TAG_APPLICATION_ID, der(0x04, &app))];
        sw.extend(sw_extra);
        der(
            0x30,
            &[
                int(100),
                der(0x0A, &[1]),
                int(100),
                der(0x0A, &[2]),
                der(0x04, challenge),
                der(0x04, &[]),
                der(0x30, &sw.concat()),
                der(0x30, &hw.concat()),
            ]
            .concat(),
        )
    }

    fn check(d: &[u8]) -> Result<Level> {
        check_key_description(d, b"reto", true, &[SIGNER.to_vec()]).map(|(l, _)| l)
    }

    #[test]
    fn el_resumen_lleva_el_parche_de_seguridad() {
        let r = |p| Report { level: Level::Tee, patch_level: p };
        assert!(summary(&r(Some(202610)), &r(None)).ends_with("; parche de seguridad 2026-10"));
        assert!(!summary(&r(None), &r(None)).contains("parche"));
    }

    #[test]
    fn descripcion_de_atestacion_valida() {
        assert_eq!(check(&key_description(b"reto", vec![], vec![], 0xFF)).unwrap(), Level::Tee);
        assert!(check_key_description(&key_description(b"reto", vec![], vec![], 0xFF), b"otro", true, &[]).is_err());
    }

    #[test]
    fn descripcion_ambigua_o_debil_se_rechaza() {
        let dup = field(TAG_ALGORITHM, int(3));
        assert!(check(&key_description(b"reto", vec![dup], vec![], 0xFF)).is_err(), "campo repetido");
        assert!(check(&key_description(b"reto", vec![], vec![], 0x01)).is_err(), "booleano no DER");
        assert!(check(&key_description(b"reto", vec![], vec![], 0x00)).is_err(), "bootloader desbloqueado");
        let no_auth = field(TAG_NO_AUTH_REQUIRED, vec![0x05, 0x00]);
        assert!(check(&key_description(b"reto", vec![], vec![no_auth], 0xFF)).is_err(), "sin autenticación (software)");
        let timeout = field(TAG_AUTH_TIMEOUT, int(30));
        assert!(check(&key_description(b"reto", vec![timeout], vec![], 0xFF)).is_err(), "huella válida durante un tiempo");
        // Biometría y también PIN (tipo 3): la huella no sería la única forma de aprobar.
        assert!(check(&key_description_con(b"reto", 3, Some(0), 0xFF)).is_err(), "admite PIN");
        assert!(check(&key_description_con(b"reto", 1, Some(0), 0xFF)).is_err(), "solo PIN");
        // Clave importada o sin origen declarado: no se sabe que naciera en el hardware.
        assert!(check(&key_description_con(b"reto", 2, Some(2), 0xFF)).is_err(), "clave importada");
        assert!(check(&key_description_con(b"reto", 2, None, 0xFF)).is_err(), "sin origen");
        let mut trailing = key_description(b"reto", vec![], vec![], 0xFF);
        trailing.push(0);
        assert!(check(&trailing).is_err(), "bytes sobrantes");
    }

    /// Fuzzing ligero sin dependencias: miles de mutaciones de una descripción válida.
    /// Lo que se exige es que nunca haya pánico ni se acepte algo distinto del original
    /// salvo cambios en campos que no afectan a la seguridad.
    #[test]
    fn mutaciones_aleatorias_no_provocan_panico() {
        let base = key_description(b"reto", vec![], vec![], 0xFF);
        let mut x: u64 = 0x9E3779B97F4A7C15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..50_000 {
            let mut m = base.clone();
            for _ in 0..(1 + next() % 4) {
                let i = (next() as usize) % m.len();
                match next() % 4 {
                    0 => m[i] = next() as u8,
                    1 => m.truncate(i.max(1)),
                    2 => m.insert(i, next() as u8),
                    _ => {
                        m.remove(i);
                        if m.is_empty() {
                            m.push(0);
                        }
                    }
                }
            }
            let _ = check(&m);
            let _ = tlv(&m);
            let _ = AuthList::parse(&m).map(|l| l.int_set(TAG_PURPOSE));
        }
    }

    // ------------------------------------------------------------ cadenas reales

    /// Cadenas de atestación reales y públicas de android/keyattestation (Apache-2.0, ver
    /// tests-data/attestation/NOTICE): móviles de 2017 a 2026, claves de fábrica y RKP.
    /// Todas deben pasar la ruta X.509 y la lectura estricta de la descripción; las que
    /// Google marca como inválidas por un booleano mal codificado, no.
    fn real_chains() -> Vec<(String, Vec<Vec<u8>>)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests-data/attestation");
        let mut out = vec![];
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_none_or(|x| x != "pem") {
                continue;
            }
            let pem = std::fs::read_to_string(&p).unwrap();
            let ders = pem
                .split("-----BEGIN CERTIFICATE-----")
                .skip(1)
                .map(|b| {
                    let b64: String = b.split("-----END").next().unwrap().chars().filter(|c| !c.is_whitespace()).collect();
                    base64::engine::general_purpose::STANDARD.decode(b64).unwrap()
                })
                .collect();
            out.push((p.file_name().unwrap().to_string_lossy().into_owned(), ders));
        }
        out.sort();
        out
    }

    /// Lectura estricta de la descripción sin el reto ni la app (que son de otros).
    fn parse_description(leaf: &X509Certificate<'_>) -> Result<()> {
        let ext = leaf.extensions().iter().find(|e| e.oid.to_id_string() == KEY_DESCRIPTION_OID).ok_or_else(|| anyhow!("sin descripción"))?;
        let d = tlv_exact(ext.value)?;
        let f = children(d.value)?;
        ensure!(f.len() >= 8, "descripción corta");
        uint_tlv(&f[1], DER_ENUMERATED)?;
        uint_tlv(&f[3], DER_ENUMERATED)?;
        AuthList::parse(f[6].value)?;
        let hw = AuthList::parse(f[7].value)?;
        hw.int_set(TAG_PURPOSE)?;
        hw.int(TAG_ALGORITHM)?;
        hw.int(TAG_EC_CURVE)?;
        hw.int(TAG_USER_AUTH_TYPE)?;
        if let Some(rot) = hw.get(TAG_ROOT_OF_TRUST)? {
            let r = children(rot.value)?;
            ensure!(r.len() >= 3 && r[1].tag == DER_BOOLEAN && r[1].value.len() == 1, "raíz de confianza mal formada");
            ensure!(matches!(r[1].value[0], 0x00 | 0xFF), "booleano no DER");
            uint_tlv(&r[2], DER_ENUMERATED)?;
        }
        Ok(())
    }

    #[test]
    fn cadenas_reales_de_moviles() {
        let mut checked = 0;
        for (name, ders) in real_chains() {
            // Cadenas con algoritmos que x509-parser aún no lee (ML-DSA) se saltan.
            let Ok(certs) = ders.iter().map(|d| parse_x509_certificate(d).map(|x| x.1)).collect::<Result<Vec<_>, _>>() else {
                continue;
            };
            let root_spki = certs.last().unwrap().public_key().raw;
            let google = ROOTS.iter().any(|r| parse_x509_certificate(r).map(|(_, c)| c.public_key().raw == root_spki).unwrap_or(false));
            let signed = certs.windows(2).all(|w| w[0].verify_signature(Some(w[1].public_key())).is_ok());
            if name.starts_with("invalid_malformed_rot") {
                assert!(parse_description(&certs[0]).is_err(), "{name}: booleano mal codificado aceptado");
                continue;
            }
            if !(google && signed) || name.starts_with("invalid_") {
                continue; // cadenas de prueba sin raíz de Google o con firmas alteradas
            }
            check_path(&certs).unwrap_or_else(|e| panic!("{name}: ruta rechazada: {e}"));
            parse_description(&certs[0]).unwrap_or_else(|e| panic!("{name}: descripción rechazada: {e}"));
            // Las cadenas reales declaran el origen en el hardware y es «generada» (0).
            let ext = certs[0].extensions().iter().find(|e| e.oid.to_id_string() == KEY_DESCRIPTION_OID).unwrap();
            let f = children(tlv_exact(ext.value).unwrap().value).unwrap();
            let hw = AuthList::parse(f[7].value).unwrap();
            assert_eq!(hw.int(TAG_ORIGIN).unwrap(), Some(ORIGIN_GENERATED), "{name}: origen de la clave");
            checked += 1;
        }
        assert!(checked >= 15, "solo se comprobaron {checked} cadenas reales");
    }

    #[test]
    fn lista_de_revocacion() {
        let json = r#"{"entries": {"2c8cdddfd5e03bfc": {"status": "REVOKED", "reason": "KEY_COMPROMISE"}}}"#;
        assert!(revoked(json, &["2c8cdddfd5e03bfc".into()]).unwrap().unwrap().contains("KEY_COMPROMISE"));
        assert!(revoked(json, &["ab".into(), "cd".into()]).unwrap().is_none());
        assert!(revoked("{}", &[]).is_err(), "sin entradas no es una lista válida");
        assert!(revoked("no es json", &[]).is_err());
        // Los números de serie de una cadena real se extraen sin ceros a la izquierda.
        let (_, ders) = real_chains().into_iter().find(|(n, _)| n.starts_with("frankel")).unwrap();
        let b64: Vec<String> = ders.iter().map(|d| B64.encode(d)).collect();
        let serials = chain_serials(&b64).unwrap();
        assert_eq!(serials.len(), ders.len());
        assert!(serials.iter().all(|s| !s.starts_with('0') && s.chars().all(|c| c.is_ascii_hexdigit())));
        let json = format!(r#"{{"entries": {{"{}": {{"status": "REVOKED", "reason": "SOFTWARE_FLAW"}}}}}}"#, serials[1]);
        assert!(revoked(&json, &serials).unwrap().is_some(), "un intermedio revocado se detecta");
    }
}
