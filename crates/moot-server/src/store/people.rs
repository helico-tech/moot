use moot_api::{Role, Time, UserKind};
use rusqlite::{OptionalExtension, Transaction, params};

use super::Result;

/// A session that is not used for this long has ended.
const SESSION: i64 = 90 * 86_400_000;

pub struct NewUser<'a> {
    pub kind: UserKind,
    pub handle: &'a str,
    pub name: &'a str,
    pub role: Role,
    /// A person has one, a bot has none.
    pub password_hash: Option<&'a str>,
}

pub fn add_user(tx: &Transaction, user: &NewUser, now: Time) -> Result<i64> {
    let kind = match user.kind {
        UserKind::Human => "human",
        UserKind::Bot => "bot",
    };
    let role = match user.role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
    };
    tx.execute(
        "INSERT INTO users (kind, handle, name, role, password_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![kind, user.handle, user.name, role, user.password_hash, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn is_deactivated(tx: &Transaction, user_id: i64) -> Result<bool> {
    let sql = "SELECT 1 FROM users WHERE id = ?1 AND deactivated_at IS NOT NULL";
    Ok(tx.prepare_cached(sql)?.exists([user_id])?)
}

/// `hash` is that of the cookie's value: see [`crate::auth::hash`].
pub fn add_session(tx: &Transaction, user_id: i64, hash: &[u8; 32], user_agent: &str, now: Time) -> Result<i64> {
    tx.execute(
        "INSERT INTO sessions (user_id, hash, user_agent, created_at, last_used_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![user_id, hash, user_agent, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

/// `hash` is that of the whole token, `moot_` included.
pub fn add_token(
    tx: &Transaction,
    user_id: i64,
    name: &str,
    hash: &[u8; 32],
    created_by: i64,
    now: Time,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO tokens (user_id, name, hash, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![user_id, name, hash, created_by, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Whose session this is, while it works.
pub fn session_user(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<Option<i64>> {
    Ok(tx
        .prepare_cached(
            "SELECT u.id FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.hash = ?1 AND s.last_used_at > ?2 AND u.deactivated_at IS NULL",
        )?
        .query_row(params![hash, now.0 - SESSION], |r| r.get(0))
        .optional()?)
}

/// Whom this token acts as, while it works.
pub fn token_user(tx: &Transaction, hash: &[u8; 32]) -> Result<Option<i64>> {
    Ok(tx
        .prepare_cached(
            "SELECT u.id FROM tokens t JOIN users u ON u.id = t.user_id
             WHERE t.hash = ?1 AND u.deactivated_at IS NULL",
        )?
        .query_row([hash], |r| r.get(0))
        .optional()?)
}
