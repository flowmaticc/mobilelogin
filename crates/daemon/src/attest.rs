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
}

// ---------------------------------------------------------------- DER mínimo

struct Tlv<'a> {
    class: u8,
    tag: u32,
    value: &'a [u8],
}

fn tlv(buf: &[u8]) -> Result<(Tlv<'_>, &[u8])> {
    let mut i = 0;
    let first = *buf.first().ok_or_else(|| anyhow!("DER truncado"))?;
    i += 1;
    let class = first >> 6;
    let mut tag = (first & 0x1f) as u32;
    if tag == 0x1f {
        tag = 0;
        loop {
            let b = *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))?;
            i += 1;
            tag = tag.checked_mul(128).ok_or_else(|| anyhow!("etiqueta DER demasiado grande"))? | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                break;
            }
        }
    }
    let l0 = *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))?;
    i += 1;
    let len = if l0 & 0x80 == 0 {
        l0 as usize
    } else {
        let n = (l0 & 0x7f) as usize;
        ensure!((1..=4).contains(&n), "longitud DER no válida");
        let mut len = 0usize;
        for _ in 0..n {
            len = (len << 8) | *buf.get(i).ok_or_else(|| anyhow!("DER truncado"))? as usize;
            i += 1;
        }
        len
    };
    let end = i.checked_add(len).filter(|&e| e <= buf.len()).ok_or_else(|| anyhow!("DER truncado"))?;
    Ok((Tlv { class, tag, value: &buf[i..end] }, &buf[end..]))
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

fn uint(v: &[u8]) -> Result<u64> {
    ensure!(!v.is_empty() && v.len() <= 9, "entero DER no válido");
    Ok(v.iter().fold(0u64, |a, b| (a << 8) | *b as u64))
}

/// Campos de una AuthorizationList, por número de etiqueta [n] EXPLICIT.
struct AuthList<'a>(Vec<Tlv<'a>>);

impl<'a> AuthList<'a> {
    fn parse(seq: &'a [u8]) -> Result<Self> {
        Ok(AuthList(children(seq)?.into_iter().filter(|t| t.class == 2).collect()))
    }

    /// Contenido interno (ya sin la envoltura EXPLICIT) de la etiqueta `n`.
    fn get(&self, n: u32) -> Result<Option<Tlv<'a>>> {
        match self.0.iter().find(|t| t.tag == n) {
            Some(t) => Ok(Some(tlv(t.value)?.0)),
            None => Ok(None),
        }
    }

    fn int(&self, n: u32) -> Result<Option<u64>> {
        self.get(n)?.map(|t| uint(t.value)).transpose()
    }

    fn has(&self, n: u32) -> bool {
        self.0.iter().any(|t| t.tag == n)
    }

    /// SET OF INTEGER (por ejemplo, purpose).
    fn int_set(&self, n: u32) -> Result<Vec<u64>> {
        match self.get(n)? {
            Some(set) => children(set.value)?.iter().map(|t| uint(t.value)).collect(),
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
const TAG_ROOT_OF_TRUST: u32 = 704;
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
    let (desc, _) = tlv(ext.value)?;
    let f = children(desc.value)?;
    ensure!(f.len() >= 8, "descripción de atestación incompleta");
    let att_level = Level::from(uint(f[1].value)?);
    let km_level = Level::from(uint(f[3].value)?);
    ensure!(f[4].value == challenge, "el reto atestado no corresponde a este emparejamiento");
    let level = att_level.min(km_level);
    ensure!(level >= Level::Tee, "la clave no está protegida por hardware (nivel {})", level.name());

    let sw = AuthList::parse(f[6].value)?;
    let hw = AuthList::parse(f[7].value)?;

    ensure!(hw.int_set(TAG_PURPOSE)?.contains(&PURPOSE_SIGN), "la clave no es de firma");
    ensure!(hw.int(TAG_ALGORITHM)? == Some(ALGORITHM_EC), "la clave no es EC");
    ensure!(hw.int(TAG_EC_CURVE)? == Some(EC_CURVE_P256), "la curva no es P-256");
    if biometric {
        ensure!(!hw.has(TAG_NO_AUTH_REQUIRED), "la clave no exige autenticación");
        let types = hw.int(TAG_USER_AUTH_TYPE)?.unwrap_or(0);
        ensure!(types & AUTH_FINGERPRINT != 0, "la clave no exige biometría");
        ensure!(!hw.has(TAG_AUTH_TIMEOUT), "la clave no exige la huella en cada firma");
    }

    let rot = hw.get(TAG_ROOT_OF_TRUST)?.ok_or_else(|| anyhow!("falta la raíz de confianza del arranque"))?;
    let r = children(rot.value)?;
    ensure!(r.len() >= 3, "raíz de confianza incompleta");
    let device_locked = r[1].value.first().copied().unwrap_or(0) != 0;
    let boot_verified = uint(r[2].value)? == 0; // 0 = Verified
    ensure!(device_locked, "el bootloader del móvil está desbloqueado");
    ensure!(boot_verified, "el arranque del móvil no está verificado");

    let app_id = sw
        .get(TAG_APPLICATION_ID)?
        .ok_or_else(|| anyhow!("la atestación no indica a qué app pertenece la clave"))?;
    check_app_id(app_id.value, APP_PACKAGE.as_bytes(), signers)?;

    Ok(Report { level })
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
    format!(
        "verificada por Google: autorización en {}, conexión en {}, arranque verificado",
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
}
