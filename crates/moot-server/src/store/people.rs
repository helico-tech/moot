use moot_api::{ApiError, ErrorCode, Me, Notify, Role, Time, User, UserKind, UserRef};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::{Result, id_in};
use crate::auth::{Caller, Key};
use crate::text;

/// A session that is not used for this long has ended.
const SESSION: i64 = 90 * 86_400_000;
/// How many sessions one person has.
const SESSIONS: u32 = 50;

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

/// What a `User` is made from, in the order `user_of` reads it.
const USER: &str = "id, kind, handle, name, role, status, created_at, deactivated_at";

fn user_of(r: &Row) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        kind: if r.get_ref(1)?.as_str()? == "bot" { UserKind::Bot } else { UserKind::Human },
        handle: r.get(2)?,
        name: r.get(3)?,
        role: role_of(r.get_ref(4)?.as_str()?),
        status: r.get(5)?,
        avatar_url: None, // nobody can have a picture yet
        created_at: Time(r.get(6)?),
        deactivated_at: r.get::<_, Option<i64>>(7)?.map(Time),
    })
}

/// Everyone who has or had an account and whose id is above `after`, the first `most` of them.
pub fn users(tx: &Transaction, after: i64, most: u32) -> Result<Vec<User>> {
    let mut all = tx.prepare_cached(&format!("SELECT {USER} FROM users WHERE id > ?1 ORDER BY id LIMIT ?2"))?;
    Ok(all.query_map(params![after, most], user_of)?.collect::<rusqlite::Result<_>>()?)
}

/// Whom somebody means. Everyone may see everyone, the deactivated too.
pub fn user(tx: &Transaction, who: &UserRef) -> Result<User> {
    let (id, handle) = match who {
        UserRef::Id(id) => (Some(*id), None),
        UserRef::Handle(text) => (id_in(text), text::handle(text).ok()),
    };
    let sql = format!("SELECT {USER} FROM users WHERE id = ?1 OR handle = ?2");
    let user = tx.prepare_cached(&sql)?.query_row(params![id, handle], user_of).optional()?;
    user.ok_or_else(|| ApiError::new(ErrorCode::NotFound, "That person doesn’t exist.").into())
}

/// A user, as they see themselves.
pub fn me(tx: &Transaction, user_id: i64) -> Result<Me> {
    let sql = format!("SELECT {USER}, notify FROM users WHERE id = ?1");
    Ok(tx
        .prepare_cached(&sql)?
        .query_row([user_id], |r| Ok(Me { user: user_of(r)?, notify: notify_of(r.get_ref(8)?.as_str()?) }))?)
}

pub(super) fn notify_of(text: &str) -> Notify {
    match text {
        "all" => Notify::All,
        "none" => Notify::None,
        _ => Notify::Mentions,
    }
}

pub(super) fn notify_text(notify: Notify) -> &'static str {
    match notify {
        Notify::All => "all",
        Notify::Mentions => "mentions",
        Notify::None => "none",
    }
}

/// Whether anyone has an account: a person or a bot, deactivated or not.
pub fn has_users(tx: &Transaction) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |r| r.get(0))?)
}

/// Whether somebody has this handle: a person or a bot, deactivated or not.
pub fn is_taken(tx: &Transaction, handle: &str) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM users WHERE handle = ?1")?.exists([handle])?)
}

pub fn set_status(tx: &Transaction, user_id: i64, status: &str) -> Result<()> {
    tx.execute("UPDATE users SET status = ?2 WHERE id = ?1", params![user_id, status])?;
    Ok(())
}

/// From here on they cannot sign in, and nothing they signed in with works.
pub fn deactivate(tx: &Transaction, user_id: i64, now: Time) -> Result<()> {
    tx.execute("UPDATE users SET deactivated_at = ?2 WHERE id = ?1", params![user_id, now.0])?;
    Ok(())
}

pub fn is_deactivated(tx: &Transaction, user_id: i64) -> Result<bool> {
    let sql = "SELECT 1 FROM users WHERE id = ?1 AND deactivated_at IS NOT NULL";
    Ok(tx.prepare_cached(sql)?.exists([user_id])?)
}

/// What signing in has to look at.
pub struct Lock {
    pub user_id: i64,
    pub password_hash: String,
    pub deactivated: bool,
}

/// `None` when nobody has this handle, and for a bot, which has no password.
pub fn lock_of(tx: &Transaction, handle: &str) -> Result<Option<Lock>> {
    let sql = "SELECT id, password_hash, deactivated_at IS NOT NULL FROM users
               WHERE handle = ?1 AND password_hash IS NOT NULL";
    let lock = |r: &Row| Ok(Lock { user_id: r.get(0)?, password_hash: r.get(1)?, deactivated: r.get(2)? });
    Ok(tx.prepare_cached(sql)?.query_row([handle], lock).optional()?)
}

/// Whether the hash that was checked is still theirs, and they may still sign in.
pub fn still_fits(tx: &Transaction, user_id: i64, password_hash: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM users WHERE id = ?1 AND password_hash = ?2 AND deactivated_at IS NULL";
    Ok(tx.prepare_cached(sql)?.exists(params![user_id, password_hash])?)
}

/// Those that nobody can use any more: see [`session_caller`].
pub(super) fn remove_old_sessions(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE last_used_at <= ?1", [now.0 - SESSION])?;
    Ok(())
}

pub fn end_session(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(())
}

/// Ends the sessions that one person has too many, those that were used longest ago. Says whether there were any.
pub fn end_old_sessions(tx: &Transaction, user_id: i64) -> Result<bool> {
    let ended = tx.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND id NOT IN (
           SELECT id FROM sessions WHERE user_id = ?1 ORDER BY last_used_at DESC, id DESC LIMIT ?2)",
        params![user_id, SESSIONS],
    )?;
    Ok(ended > 0)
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

/// Notes that this is used now, unless it was after `before`. Says whether it did.
pub fn use_key(tx: &Transaction, key: Key, now: Time, before: Time) -> Result<bool> {
    let (sql, id) = match key {
        Key::Session(id) => ("UPDATE sessions SET last_used_at = ?2 WHERE id = ?1 AND last_used_at <= ?3", id),
        Key::Token(id) => ("UPDATE tokens SET last_used_at = ?2 WHERE id = ?1 AND ifnull(last_used_at, 0) <= ?3", id),
    };
    Ok(tx.execute(sql, params![id, now.0, before.0])? > 0)
}

/// Whose session this is, while it works.
pub fn session_caller(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<Option<Caller>> {
    Ok(tx
        .prepare_cached(
            "SELECT u.id, u.role, s.id, s.last_used_at FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.hash = ?1 AND s.last_used_at > ?2 AND u.deactivated_at IS NULL",
        )?
        .query_row(params![hash, now.0 - SESSION], |r| caller(r, Key::Session))
        .optional()?)
}

/// Whom this token acts as, while it works.
pub fn token_caller(tx: &Transaction, hash: &[u8; 32]) -> Result<Option<Caller>> {
    Ok(tx
        .prepare_cached(
            "SELECT u.id, u.role, t.id, t.last_used_at FROM tokens t JOIN users u ON u.id = t.user_id
             WHERE t.hash = ?1 AND u.deactivated_at IS NULL",
        )?
        .query_row([hash], |r| caller(r, Key::Token))
        .optional()?)
}

/// From the person's id and role, and the id and last use of what they came with.
fn caller(r: &Row, key: fn(i64) -> Key) -> rusqlite::Result<Caller> {
    let role = role_of(r.get_ref(1)?.as_str()?);
    Ok(Caller { id: r.get(0)?, role, key: key(r.get(2)?), used_at: r.get::<_, Option<i64>>(3)?.map(Time) })
}

fn role_of(text: &str) -> Role {
    match text {
        "owner" => Role::Owner,
        "admin" => Role::Admin,
        _ => Role::Member,
    }
}
