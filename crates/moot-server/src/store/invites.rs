use moot_api::Time;
use rusqlite::{Transaction, params};

use super::Result;

/// Makes the setup link with this token the one that works. `hash` is that of the token: see [`crate::auth::hash`].
pub fn add_setup_link(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<()> {
    remove_setup_link(tx)?;
    tx.execute("INSERT INTO invites (kind, hash, created_at) VALUES ('setup', ?1, ?2)", params![hash, now.0])?;
    Ok(())
}

pub fn is_setup_link(tx: &Transaction, hash: &[u8; 32]) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM invites WHERE kind = 'setup' AND hash = ?1")?.exists([hash])?)
}

pub fn remove_setup_link(tx: &Transaction) -> Result<()> {
    tx.execute("DELETE FROM invites WHERE kind = 'setup'", [])?;
    Ok(())
}
