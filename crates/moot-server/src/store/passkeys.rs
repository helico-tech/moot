//! The passkeys, in the server's database. What the library needs of one is JSON that only it reads.

use moot_api::{ApiError, ErrorCode, Passkey, Time};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::Result;
use crate::auth::SignedIn;
use crate::passkeys::New;
use crate::store::Uid;

/// Keeps a new passkey for an account. Each is there once, whoever has it.
pub fn add_passkey(tx: &Transaction, account_id: i64, new: &New, now: Time) -> Result<i64> {
    let id = new.passkey.cred_id();
    if tx.prepare_cached("SELECT 1 FROM passkeys WHERE credential_id = ?1")?.exists([id])? {
        return Err(ApiError::new(ErrorCode::Conflict, "That passkey is in use already.").into());
    }
    tx.execute(
        "INSERT INTO passkeys (account_id, credential_id, data, host, name, created_at, last_used_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![account_id, id, serde_json::to_string(&new.passkey)?, new.host, new.name, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

/// A passkey, for whoever shows that they have the other half.
pub struct Known {
    pub id: i64,
    pub account_id: i64,
    pub uid: Uid,
    pub passkey: webauthn_rs::prelude::Passkey,
}

/// The one with this id of its own, if it is of this host name.
pub fn known_passkey(tx: &Transaction, credential_id: &[u8], host: &str) -> Result<Option<Known>> {
    let sql = "SELECT p.id, a.id, a.uid, p.data FROM passkeys p JOIN accounts a ON a.id = p.account_id
               WHERE p.credential_id = ?1 AND p.host = ?2";
    let row = |r: &Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?));
    let known = tx.prepare_cached(sql)?.query_row(params![credential_id, host], row).optional()?;
    let known = known
        .map(|(id, account_id, uid, data)| Ok(Known { id, account_id, uid, passkey: serde_json::from_str(&data)? }));
    known.transpose()
}

/// Notes that it was used now, and what that changed in it.
pub fn use_passkey(tx: &Transaction, known: &Known, now: Time) -> Result<()> {
    let sql = "UPDATE passkeys SET data = ?2, last_used_at = ?3 WHERE id = ?1";
    tx.execute(sql, params![known.id, serde_json::to_string(&known.passkey)?, now.0])?;
    Ok(())
}

/// What an account has at a host name, for a device that must not get a second one.
pub fn credential_ids(tx: &Transaction, account_id: i64, host: &str) -> Result<Vec<Vec<u8>>> {
    let sql = "SELECT credential_id FROM passkeys WHERE account_id = ?1 AND host = ?2 ORDER BY id";
    let mut all = tx.prepare_cached(sql)?;
    Ok(all.query_map(params![account_id, host], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// Those of whoever asks, last used first. `here`: the host name that they ask at.
pub fn passkeys(tx: &Transaction, me: &SignedIn, here: Option<&str>) -> Result<Vec<Passkey>> {
    let sql = "SELECT id, name, host, created_at, last_used_at FROM passkeys WHERE account_id = ?1
               ORDER BY last_used_at DESC, id DESC";
    let one = |r: &Row| {
        let (id, host): (i64, String) = (r.get(0)?, r.get(2)?);
        Ok(Passkey {
            id,
            name: r.get(1)?,
            current: me.passkey == Some(id),
            works_here: here == Some(host.as_str()),
            host,
            created_at: Time(r.get(3)?),
            last_used_at: Time(r.get(4)?),
        })
    };
    Ok(tx.prepare_cached(sql)?.query_map([me.id], one)?.collect::<rusqlite::Result<_>>()?)
}

/// The host names that there are passkeys for.
pub fn passkey_hosts(tx: &Transaction) -> Result<Vec<String>> {
    let mut all = tx.prepare_cached("SELECT DISTINCT host FROM passkeys ORDER BY host")?;
    Ok(all.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

pub fn rename_passkey(tx: &Transaction, id: i64, name: &str) -> Result<()> {
    tx.execute("UPDATE passkeys SET name = ?2 WHERE id = ?1", params![id, name])?;
    Ok(())
}

/// Removes it, and ends every session that was opened with it but this one.
pub fn remove_passkey(tx: &Transaction, id: i64, but: i64) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE passkey_id = ?1 AND id <> ?2", [id, but])?;
    tx.execute("DELETE FROM passkeys WHERE id = ?1", [id])?;
    Ok(())
}
