//! The server's database: the people, and what they are signed in with.

use std::collections::HashMap;

pub use moot_api::Account;
use moot_api::Time;
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::Result;
use crate::auth::SignedIn;

/// A session that is not used for this long has ended.
const SESSION: i64 = 90 * 86_400_000;
/// How many sessions one account has.
const SESSIONS: u32 = 50;

/// What a workspace knows an account by: random, so that no number of another backup can be taken for it.
pub type Uid = [u8; 16];
/// The handle of every account.
pub type Handles = HashMap<Uid, String>;

pub struct NewAccount<'a> {
    pub uid: Uid,
    pub handle: &'a str,
    pub name: &'a str,
    pub password_hash: &'a str,
    pub server_admin: bool,
}

pub fn add_account(tx: &Transaction, account: &NewAccount, now: Time) -> Result<i64> {
    let NewAccount { uid, handle, name, password_hash, server_admin } = account;
    tx.execute(
        "INSERT INTO accounts (uid, handle, name, password_hash, server_admin, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![uid, handle, name, password_hash, server_admin, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn account(tx: &Transaction, id: i64) -> Result<Account> {
    let sql = "SELECT id, handle, name, server_admin, created_at FROM accounts WHERE id = ?1";
    let account = |r: &Row| {
        Ok(Account {
            id: r.get(0)?,
            handle: r.get(1)?,
            name: r.get(2)?,
            server_admin: r.get(3)?,
            created_at: Time(r.get(4)?),
        })
    };
    Ok(tx.prepare_cached(sql)?.query_row([id], account)?)
}

/// Whether anyone has an account: then moot is set up.
pub fn has_accounts(tx: &Transaction) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM accounts)", [], |r| r.get(0))?)
}

/// Whether an account has this handle.
pub fn has_handle(tx: &Transaction, handle: &str) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM accounts WHERE handle = ?1")?.exists([handle])?)
}

// shortcut: reads every account, look up only those that a workspace asks for when a server has tens of thousands
pub fn handles(tx: &Transaction) -> Result<Handles> {
    let mut all = tx.prepare_cached("SELECT uid, handle FROM accounts")?;
    Ok(all.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// What signing in has to look at.
pub struct Lock {
    pub account_id: i64,
    pub password_hash: String,
}

/// `None` when no account has this handle.
pub fn lock_of(tx: &Transaction, handle: &str) -> Result<Option<Lock>> {
    let sql = "SELECT id, password_hash FROM accounts WHERE handle = ?1 AND password_hash IS NOT NULL";
    let lock = |r: &Row| Ok(Lock { account_id: r.get(0)?, password_hash: r.get(1)? });
    Ok(tx.prepare_cached(sql)?.query_row([handle], lock).optional()?)
}

/// Whether the hash that was checked is still theirs.
pub fn still_fits(tx: &Transaction, account_id: i64, password_hash: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM accounts WHERE id = ?1 AND password_hash = ?2";
    Ok(tx.prepare_cached(sql)?.exists(params![account_id, password_hash])?)
}

/// `hash` is that of the cookie's value: see [`crate::auth::hash`].
pub fn add_session(tx: &Transaction, account_id: i64, hash: &[u8; 32], user_agent: &str, now: Time) -> Result<i64> {
    tx.execute(
        "INSERT INTO sessions (account_id, hash, verified_at, user_agent, created_at, last_used_at)
         VALUES (?1, ?2, ?4, ?3, ?4, ?4)",
        params![account_id, hash, user_agent, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Whose session this is, while it works.
pub fn session(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<Option<SignedIn>> {
    let sql = "SELECT a.id, a.uid, a.server_admin, s.id, s.last_used_at
               FROM sessions s JOIN accounts a ON a.id = s.account_id WHERE s.hash = ?1 AND s.last_used_at > ?2";
    let signed_in = |r: &Row| {
        Ok(SignedIn {
            id: r.get(0)?,
            uid: r.get(1)?,
            server_admin: r.get(2)?,
            session: r.get(3)?,
            used_at: Time(r.get(4)?),
        })
    };
    Ok(tx.prepare_cached(sql)?.query_row(params![hash, now.0 - SESSION], signed_in).optional()?)
}

/// Whether this session still works.
pub fn still_signed_in(tx: &Transaction, session: i64, now: Time) -> Result<bool> {
    let sql = "SELECT 1 FROM sessions WHERE id = ?1 AND last_used_at > ?2";
    Ok(tx.prepare_cached(sql)?.exists([session, now.0 - SESSION])?)
}

/// Notes that this session is used now, unless it was after `before`. Says whether it did.
pub fn use_session(tx: &Transaction, id: i64, now: Time, before: Time) -> Result<bool> {
    let sql = "UPDATE sessions SET last_used_at = ?2 WHERE id = ?1 AND last_used_at <= ?3";
    Ok(tx.execute(sql, [id, now.0, before.0])? > 0)
}

pub fn end_session(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(())
}

/// Ends the sessions that one account has too many, those that were used longest ago. Says whether there were any.
pub fn end_old_sessions(tx: &Transaction, account_id: i64) -> Result<bool> {
    let ended = tx.execute(
        "DELETE FROM sessions WHERE account_id = ?1 AND id NOT IN (
           SELECT id FROM sessions WHERE account_id = ?1 ORDER BY last_used_at DESC, id DESC LIMIT ?2)",
        params![account_id, SESSIONS],
    )?;
    Ok(ended > 0)
}

/// Those that nobody can use any more: see [`session`].
pub(super) fn remove_old_sessions(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE last_used_at <= ?1", [now.0 - SESSION])?;
    Ok(())
}

/// Makes the setup link with this token the one that works. `hash` is that of the token: see [`crate::auth::hash`].
pub fn add_setup_link(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<()> {
    remove_setup_link(tx)?;
    tx.execute("INSERT INTO links (kind, hash, created_at) VALUES ('setup', ?1, ?2)", params![hash, now.0])?;
    Ok(())
}

pub fn is_setup_link(tx: &Transaction, hash: &[u8; 32]) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM links WHERE kind = 'setup' AND hash = ?1")?.exists([hash])?)
}

pub fn remove_setup_link(tx: &Transaction) -> Result<()> {
    tx.execute("DELETE FROM links WHERE kind = 'setup'", [])?;
    Ok(())
}
