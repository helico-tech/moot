use moot_api::Time;
use rusqlite::{Transaction, params};

use super::Result;

/// False when it was there already. Two on one message never have the same time, so that their order is the one in which they
/// came.
pub fn add_reaction(tx: &Transaction, message_id: i64, user_id: i64, emoji: &str, now: Time) -> Result<bool> {
    let sql = "INSERT INTO reactions (message_id, user_id, emoji, created_at)
               SELECT ?1, ?2, ?3, max(?4, ifnull(max(created_at) + 1, 0)) FROM reactions WHERE message_id = ?1
               ON CONFLICT DO NOTHING";
    Ok(tx.prepare_cached(sql)?.execute(params![message_id, user_id, emoji, now.0])? > 0)
}

/// False when it was not there.
pub fn remove_reaction(tx: &Transaction, message_id: i64, user_id: i64, emoji: &str) -> Result<bool> {
    let sql = "DELETE FROM reactions WHERE message_id = ?1 AND user_id = ?2 AND emoji = ?3";
    Ok(tx.prepare_cached(sql)?.execute(params![message_id, user_id, emoji])? > 0)
}
