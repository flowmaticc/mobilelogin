// SPDX-License-Identifier: Apache-2.0
//! Base de datos SQLite: dispositivos, códigos de emparejamiento, solicitudes y auditoría.
//! Solo guarda claves públicas y hashes; nunca contraseñas ni secretos que den acceso.

use anyhow::Result;
use mobilelogin_proto::{now, random_hex, AuditEntry, AuthChallenge, DeviceInfo};
use rusqlite::{params, Connection, OptionalExtension};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    user TEXT NOT NULL,
    auth_pubkey TEXT NOT NULL,
    conn_pubkey TEXT NOT NULL,
    attestation TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
);
CREATE TABLE IF NOT EXISTS pairing_tokens (
    secret_hash TEXT PRIMARY KEY,
    user TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER
);
CREATE TABLE IF NOT EXISTS requests (
    id TEXT PRIMARY KEY,
    nonce TEXT NOT NULL UNIQUE,
    host_id TEXT NOT NULL,
    user TEXT NOT NULL,
    service TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    state TEXT NOT NULL,
    device_id TEXT,
    decided_at INTEGER,
    consumed_at INTEGER
);
CREATE TABLE IF NOT EXISTS tokens (
    token_hash TEXT PRIMARY KEY,
    user TEXT NOT NULL,
    request_id TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER
);
CREATE TABLE IF NOT EXISTS audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts INTEGER NOT NULL,
    event TEXT NOT NULL,
    user TEXT,
    device_id TEXT,
    request_id TEXT,
    detail TEXT
);
";

pub struct Device {
    pub user: String,
    pub auth_pubkey: String,
    pub conn_pubkey: String,
    pub revoked: bool,
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    let c = Connection::open(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    c.execute_batch(SCHEMA)?;
    migrate_columns(&c)?;
    Ok(c)
}

/// Columnas añadidas en versiones posteriores. Solo se ignora «ya existe»; cualquier otro error (disco lleno, base
/// dañada) se comunica.
fn migrate_columns(c: &Connection) -> Result<()> {
    for col in [
        "att_serials TEXT",                                // series de la atestación al vincular (revocación posterior)
        "att_revoked_noted INTEGER NOT NULL DEFAULT 0",    // ya se avisó de una revocación
        "app_version_code INTEGER",
        "app_version TEXT",
    ] {
        if let Err(e) = c.execute(&format!("ALTER TABLE devices ADD COLUMN {col}"), []) {
            if !e.to_string().contains("duplicate column name") {
                return Err(e.into());
            }
        }
    }
    Ok(())
}

/// Identificador estable de este equipo; se crea la primera vez.
pub fn host_id(c: &Connection) -> Result<String> {
    let existing: Option<String> = c
        .query_row("SELECT value FROM meta WHERE key = 'host_id'", [], |r| r.get(0))
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = random_hex(16);
    c.execute("INSERT INTO meta (key, value) VALUES ('host_id', ?1)", [&id])?;
    Ok(id)
}

pub fn meta_get(c: &Connection, key: &str) -> Result<Option<String>> {
    Ok(c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

pub fn meta_set(c: &Connection, key: &str, value: &str) -> Result<()> {
    c.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn audit(
    c: &Connection,
    event: &str,
    user: Option<&str>,
    device_id: Option<&str>,
    request_id: Option<&str>,
    detail: &str,
) -> Result<()> {
    c.execute(
        "INSERT INTO audit (ts, event, user, device_id, request_id, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![now(), event, user, device_id, request_id, detail],
    )?;
    Ok(())
}

/// Actividad de un móvil y de su usuario (lo que ve el móvil en el menú de ese PC).
pub fn list_audit_for(c: &Connection, user: &str, device_id: &str, limit: u32) -> Result<Vec<AuditEntry>> {
    let mut st = c.prepare(
        "SELECT ts, event, user, device_id, request_id, detail FROM audit \
         WHERE user = ?1 OR device_id = ?2 ORDER BY id DESC LIMIT ?3",
    )?;
    let rows = st.query_map(params![user, device_id, limit], |r| {
        Ok(AuditEntry {
            ts: r.get(0)?,
            event: r.get(1)?,
            user: r.get(2)?,
            device_id: r.get(3)?,
            request_id: r.get(4)?,
            detail: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn list_audit(c: &Connection, limit: u32) -> Result<Vec<AuditEntry>> {
    let mut st = c.prepare(
        "SELECT ts, event, user, device_id, request_id, detail FROM audit ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit], |r| {
        Ok(AuditEntry {
            ts: r.get(0)?,
            event: r.get(1)?,
            user: r.get(2)?,
            device_id: r.get(3)?,
            request_id: r.get(4)?,
            detail: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn insert_pairing(c: &Connection, secret_hash: &str, user: &str, expires_at: i64) -> Result<()> {
    c.execute(
        "INSERT INTO pairing_tokens (secret_hash, user, expires_at) VALUES (?1, ?2, ?3)",
        params![secret_hash, user, expires_at],
    )?;
    Ok(())
}

/// ¿Existe un código de emparejamiento vigente y sin usar? No lo consume.
pub fn pairing_valid(c: &Connection, secret_hash: &str) -> Result<bool> {
    let n: i64 = c.query_row(
        "SELECT COUNT(*) FROM pairing_tokens WHERE secret_hash = ?1 AND used_at IS NULL AND expires_at >= ?2",
        params![secret_hash, now()],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Consume un código de emparejamiento válido (un solo uso) y devuelve su usuario.
pub fn take_pairing(c: &Connection, secret_hash: &str) -> Result<Option<String>> {
    let t = now();
    let user: Option<String> = c
        .query_row(
            "SELECT user FROM pairing_tokens WHERE secret_hash = ?1 AND used_at IS NULL AND expires_at >= ?2",
            params![secret_hash, t],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(u) = user {
        let n = c.execute(
            "UPDATE pairing_tokens SET used_at = ?2 WHERE secret_hash = ?1 AND used_at IS NULL",
            params![secret_hash, t],
        )?;
        if n == 1 {
            return Ok(Some(u));
        }
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
pub fn insert_device(
    c: &Connection,
    id: &str,
    name: &str,
    user: &str,
    auth_pubkey: &str,
    conn_pubkey: &str,
    attestation: &str,
    serials: &str,
) -> Result<()> {
    c.execute(
        "INSERT INTO devices (id, name, user, auth_pubkey, conn_pubkey, attestation, created_at, att_serials)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, name, user, auth_pubkey, conn_pubkey, attestation, now(), serials],
    )?;
    Ok(())
}

/// Móviles activos con atestación verificada de los que aún no se avisó de una revocación: (id, usuario, serie).
pub fn devices_to_recheck(c: &Connection) -> Result<Vec<(String, String, Vec<String>)>> {
    let mut st = c.prepare(
        "SELECT id, user, att_serials FROM devices WHERE revoked_at IS NULL AND att_revoked_noted = 0 AND att_serials IS NOT NULL AND att_serials != ''",
    )?;
    let rows = st.query_map([], |r| {
        let serials: String = r.get(2)?;
        Ok((r.get(0)?, r.get(1)?, serials.split(',').map(str::to_string).collect()))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn mark_revoked_noted(c: &Connection, id: &str) -> Result<()> {
    c.execute("UPDATE devices SET att_revoked_noted = 1 WHERE id = ?1", [id])?;
    Ok(())
}

pub fn get_device(c: &Connection, id: &str) -> Result<Option<Device>> {
    Ok(c.query_row(
        "SELECT user, auth_pubkey, conn_pubkey, revoked_at FROM devices WHERE id = ?1",
        [id],
        |r| {
            Ok(Device {
                user: r.get(0)?,
                auth_pubkey: r.get(1)?,
                conn_pubkey: r.get(2)?,
                revoked: r.get::<_, Option<i64>>(3)?.is_some(),
            })
        },
    )
    .optional()?)
}

pub fn device_active(c: &Connection, id: &str) -> Result<bool> {
    Ok(get_device(c, id)?.map(|d| !d.revoked).unwrap_or(false))
}

pub fn list_devices(c: &Connection) -> Result<Vec<DeviceInfo>> {
    let mut st = c.prepare(
        "SELECT id, name, user, attestation, created_at, revoked_at, app_version, app_version_code FROM devices ORDER BY created_at",
    )?;
    let rows = st.query_map([], |r| {
        Ok(DeviceInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            user: r.get(2)?,
            attestation: r.get(3)?,
            created_at: r.get(4)?,
            revoked_at: r.get(5)?,
            app_version: r.get(6)?,
            app_version_code: r.get(7)?,
            app_status: None,
            connected: false,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn set_app_version_code(c: &Connection, id: &str, code: i64) -> Result<()> {
    c.execute("UPDATE devices SET app_version_code = ?2 WHERE id = ?1", params![id, code])?;
    Ok(())
}

pub fn set_app_version(c: &Connection, id: &str, version: &str) -> Result<()> {
    c.execute("UPDATE devices SET app_version = ?2 WHERE id = ?1", params![id, version])?;
    Ok(())
}

pub fn revoke(c: &Connection, id: &str) -> Result<bool> {
    let n = c.execute(
        "UPDATE devices SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
        params![id, now()],
    )?;
    Ok(n == 1)
}

pub fn insert_request(c: &Connection, ch: &AuthChallenge) -> Result<()> {
    c.execute(
        "INSERT INTO requests (id, nonce, host_id, user, service, created_at, expires_at, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')",
        params![ch.request_id, ch.nonce, ch.host_id, ch.user, ch.service, ch.created_at, ch.expires_at],
    )?;
    Ok(())
}

/// Devuelve el desafío tal como lo guardó el PC y su estado actual.
pub fn get_request(c: &Connection, id: &str) -> Result<Option<(AuthChallenge, String)>> {
    Ok(c.query_row(
        "SELECT id, nonce, host_id, user, service, created_at, expires_at, state FROM requests WHERE id = ?1",
        [id],
        |r| {
            Ok((
                AuthChallenge {
                    request_id: r.get(0)?,
                    nonce: r.get(1)?,
                    host_id: r.get(2)?,
                    user: r.get(3)?,
                    service: r.get(4)?,
                    created_at: r.get(5)?,
                    expires_at: r.get(6)?,
                },
                r.get(7)?,
            ))
        },
    )
    .optional()?)
}

/// Transición atómica `pending → approved|denied`. Falso si ya no estaba pendiente.
pub fn decide(c: &Connection, id: &str, device_id: &str, state: &str) -> Result<bool> {
    let n = c.execute(
        "UPDATE requests SET state = ?3, device_id = ?2, decided_at = ?4 WHERE id = ?1 AND state = 'pending'",
        params![id, device_id, state, now()],
    )?;
    Ok(n == 1)
}

/// Cierra una solicitud pendiente con otro estado (expired, no_device).
pub fn finish_if_pending(c: &Connection, id: &str, state: &str) -> Result<bool> {
    let n = c.execute(
        "UPDATE requests SET state = ?2, decided_at = ?3 WHERE id = ?1 AND state = 'pending'",
        params![id, state, now()],
    )?;
    Ok(n == 1)
}

fn challenge_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AuthChallenge> {
    Ok(AuthChallenge {
        request_id: r.get(0)?,
        nonce: r.get(1)?,
        host_id: r.get(2)?,
        user: r.get(3)?,
        service: r.get(4)?,
        created_at: r.get(5)?,
        expires_at: r.get(6)?,
    })
}

const CHALLENGE_COLS: &str = "id, nonce, host_id, user, service, created_at, expires_at";

/// Solicitudes pendientes y vigentes de un usuario (para entregarlas cuando el móvil se conecte).
pub fn pending_for_user(c: &Connection, user: &str) -> Result<Vec<AuthChallenge>> {
    let mut st = c.prepare(&format!(
        "SELECT {CHALLENGE_COLS} FROM requests WHERE user = ?1 AND state = 'pending' AND expires_at > ?2 ORDER BY created_at"
    ))?;
    let rows = st.query_map(params![user, now()], challenge_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Solicitud pendiente reciente del mismo usuario y servicio (para no repetir avisos).
pub fn recent_pending(c: &Connection, user: &str, service: &str, since: i64) -> Result<Option<AuthChallenge>> {
    Ok(c.query_row(
        &format!(
            "SELECT {CHALLENGE_COLS} FROM requests WHERE user = ?1 AND service = ?2 AND state = 'pending' \
             AND created_at >= ?3 AND expires_at > ?4 ORDER BY created_at DESC LIMIT 1"
        ),
        params![user, service, since, now()],
        challenge_row,
    )
    .optional()?)
}

/// Cancela las solicitudes pendientes de un usuario. Devuelve sus ids.
pub fn cancel_pending_for_user(c: &Connection, user: &str) -> Result<Vec<String>> {
    let ids: Vec<String> = {
        let mut st = c.prepare("SELECT id FROM requests WHERE user = ?1 AND state = 'pending'")?;
        let rows = st.query_map([user], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    c.execute(
        "UPDATE requests SET state = 'cancelled', decided_at = ?2 WHERE user = ?1 AND state = 'pending'",
        params![user, now()],
    )?;
    Ok(ids)
}

pub fn insert_token(c: &Connection, token_hash: &str, user: &str, request_id: &str, expires_at: i64) -> Result<()> {
    c.execute(
        "INSERT INTO tokens (token_hash, user, request_id, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![token_hash, user, request_id, expires_at],
    )?;
    Ok(())
}

/// Canjea un token (un solo uso, sin caducar). Devuelve (usuario, id de solicitud).
pub fn redeem_token(c: &Connection, token_hash: &str) -> Result<Option<(String, String)>> {
    let t = now();
    let row: Option<(String, String)> = c
        .query_row(
            "SELECT user, request_id FROM tokens WHERE token_hash = ?1 AND used_at IS NULL AND expires_at >= ?2",
            params![token_hash, t],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if row.is_some() {
        let n = c.execute(
            "UPDATE tokens SET used_at = ?2 WHERE token_hash = ?1 AND used_at IS NULL",
            params![token_hash, t],
        )?;
        if n != 1 {
            return Ok(None);
        }
    }
    Ok(row)
}

/// Borra datos antiguos: solicitudes y tokens de más de 30 días, códigos de vinculación
/// caducados y auditoría de más de 365 días (o por encima de 50 000 entradas).
pub fn prune(c: &Connection) -> Result<usize> {
    let t = now();
    let mut n = 0;
    n += c.execute("DELETE FROM requests WHERE created_at < ?1", [t - 30 * 86_400])?;
    n += c.execute("DELETE FROM tokens WHERE expires_at < ?1", [t - 86_400])?;
    n += c.execute("DELETE FROM pairing_tokens WHERE expires_at < ?1", [t - 86_400])?;
    n += c.execute("DELETE FROM audit WHERE ts < ?1", [t - 365 * 86_400])?;
    n += c.execute(
        "DELETE FROM audit WHERE id <= (SELECT id FROM audit ORDER BY id DESC LIMIT 1 OFFSET 50000)",
        [],
    )?;
    Ok(n)
}

/// Transición atómica `approved → consumed`: una aprobación solo se usa una vez.
pub fn consume(c: &Connection, id: &str) -> Result<bool> {
    let n = c.execute(
        "UPDATE requests SET state = 'consumed', consumed_at = ?2 WHERE id = ?1 AND state = 'approved'",
        params![id, now()],
    )?;
    Ok(n == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisar_la_revocacion_de_los_moviles_vinculados() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        migrate_columns(&c).unwrap();
        insert_device(&c, "d1", "Pixel", "ana", "a", "c", "verificada", "aa,bb").unwrap();
        insert_device(&c, "d2", "Simulador", "ana", "a2", "c2", "sin verificar", "").unwrap();
        let todo = devices_to_recheck(&c).unwrap();
        assert_eq!(todo.len(), 1, "solo el que tiene números de serie de atestación");
        assert_eq!(todo[0].0, "d1");
        assert_eq!(todo[0].2, vec!["aa".to_string(), "bb".to_string()]);
        mark_revoked_noted(&c, "d1").unwrap();
        assert!(devices_to_recheck(&c).unwrap().is_empty(), "ya avisado: no se repite");
    }

    #[test]
    fn el_codigo_de_emparejamiento_se_comprueba_sin_gastarlo() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        insert_pairing(&c, "h1", "ana", now() + 60).unwrap();
        assert!(pairing_valid(&c, "h1").unwrap());
        assert!(pairing_valid(&c, "h1").unwrap(), "comprobarlo no lo consume");
        assert!(!pairing_valid(&c, "otro").unwrap(), "código inventado");
        assert_eq!(take_pairing(&c, "h1").unwrap().as_deref(), Some("ana"));
        assert!(!pairing_valid(&c, "h1").unwrap(), "ya usado");
        insert_pairing(&c, "h2", "ana", now() - 1).unwrap();
        assert!(!pairing_valid(&c, "h2").unwrap(), "caducado");
    }
}
