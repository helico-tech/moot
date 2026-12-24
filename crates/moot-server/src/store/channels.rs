use moot_api::{ChannelKind, Time};
use rusqlite::{Transaction, params};

use super::Result;

/// `None` until it is set up.
pub fn workspace_name(tx: &Transaction) -> Result<Option<String>> {
    Ok(tx.query_row("SELECT nullif(name, '') FROM workspace", [], |r| r.get(0))?)
}

/// Names the workspace and says where everyone starts.
pub fn name_workspace(tx: &Transaction, name: &str, general_id: Option<i64>) -> Result<()> {
    tx.execute("UPDATE workspace SET name = ?1, general_id = ?2", params![name, general_id])?;
    Ok(())
}

/// A public or a private channel, with nobody in it yet.
pub fn add_channel(tx: &Transaction, kind: ChannelKind, name: &str, created_by: i64, now: Time) -> Result<i64> {
    let kind = match kind {
        ChannelKind::Public => "public",
        ChannelKind::Private => "private",
        ChannelKind::Dm => "dm",
    };
    tx.execute(
        "INSERT INTO channels (kind, name, created_by, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![kind, name, created_by, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn add_member(tx: &Transaction, channel_id: i64, user_id: i64, now: Time) -> Result<()> {
    tx.execute(
        "INSERT INTO members (channel_id, user_id, joined_at) VALUES (?1, ?2, ?3)",
        params![channel_id, user_id, now.0],
    )?;
    Ok(())
}
