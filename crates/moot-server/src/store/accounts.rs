//! The server's database: the people, and what they are signed in with.

use std::collections::{HashMap, HashSet};

pub use moot_api::Account;
use moot_api::{ApiError, ErrorCode, ServerAccount, Session, Time};

use super::{OptionalExtension, QueryResult, Result, Row, Transaction, bind::params};
use crate::auth::{OpenSession, SignedIn, With};
use crate::identity::ProviderIdentity as Identity;

/// A session that is not used for this long has ended.
pub(super) const SESSION: i64 = 90 * 86_400_000;
/// A sign-in link that nobody used in this time has ended.
const LINK: i64 = 3_600_000;
/// The same for one that a program asked for: it stands in a conversation or a terminal.
const LINK_FOR_PROGRAM: i64 = 10 * 60_000;
/// How long a handle that somebody gave up is kept for them.
const KEPT: i64 = 30 * 86_400_000;
/// How many sessions one account has.
pub const SESSIONS: u32 = 50;

/// What a workspace knows an account by: random, so that no number of another backup can be taken for it.
pub type Uid = [u8; 16];
/// Every handle that is of an account, or kept for one.
#[derive(Debug, Default)]
pub struct Handles {
    pub of: HashMap<Uid, String>,
    /// The number to report for a repaired handle. Neither the handle nor the passkey's uid goes in the log.
    pub ids: HashMap<Uid, i64>,
    /// Those that somebody gave up not long ago.
    pub kept: HashSet<String>,
}

pub struct NewAccount<'a> {
    pub uid: Uid,
    pub handle: &'a str,
    pub name: &'a str,
    pub server_admin: bool,
}

pub fn add_account(tx: &Transaction, account: &NewAccount, now: Time) -> Result<i64> {
    let NewAccount { uid, handle, name, server_admin } = account;
    Ok(tx.query_row(
        "INSERT INTO accounts (uid, handle, name, server_admin, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
        params![uid, handle, name, server_admin, now.0],
        |r| r.get(0),
    )?)
}

pub fn account(tx: &Transaction, id: i64) -> Result<Account> {
    let nobody = || ApiError::new(ErrorCode::NotFound, "There is no such account.");
    let sql = "SELECT id, handle, name, server_admin, created_at FROM accounts WHERE id = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([id], account_of).optional()?.ok_or_else(nobody)?)
}

/// From a row that starts with the id, the handle, the name, the admin and the time.
fn account_of(r: &Row) -> QueryResult<Account> {
    Ok(Account {
        id: r.get(0)?,
        handle: r.get(1)?,
        name: r.get(2)?,
        server_admin: r.get(3)?,
        created_at: Time(r.get(4)?),
    })
}

/// The accounts whose id is above `after`, the first `most` of them: which workspaces each is in, and when they were last here.
pub fn all_accounts(tx: &Transaction, after: i64, most: u32) -> Result<Vec<ServerAccount>> {
    let sql = "SELECT id, handle, name, server_admin, created_at,
                      (SELECT max(last_used_at) FROM sessions WHERE account_id = accounts.id)
               FROM accounts WHERE id > ?1 ORDER BY id LIMIT ?2";
    let one = |r: &Row| {
        let Account { id, handle, name, server_admin, created_at } = account_of(r)?;
        let last_used_at = r.get::<_, Option<i64>>(5)?.map(Time);
        let workspace_addresses = Vec::new();
        Ok(ServerAccount { id, handle, name, server_admin, created_at, workspace_addresses, last_used_at })
    };
    // A valid cursor can exceed the exact JS integer range. SQLite compares the decimal text as an integer.
    #[cfg(target_arch = "wasm32")]
    let after = after.to_string();
    let mut all = tx.prepare_cached(sql)?.query_map(params![after, most], one)?.collect::<QueryResult<Vec<_>>>()?;
    for one in &mut all {
        one.workspace_addresses = super::workspaces::addresses_of(tx, one.id)?;
    }
    Ok(all)
}

/// Gives an account another handle, one that [`handle_is_free`] for it. The one that it had is kept for it for 30 days.
pub fn change_handle(tx: &Transaction, id: i64, handle: &str, now: Time) -> Result<()> {
    tx.execute("DELETE FROM old_handles WHERE handle = ?1", [handle])?;
    tx.execute(
        "INSERT INTO old_handles (handle, account_id, until) SELECT handle, id, ?2 FROM accounts WHERE id = ?1
         ON CONFLICT (handle) DO UPDATE SET account_id = excluded.account_id, until = excluded.until",
        [id, now.0 + KEPT],
    )?;
    tx.execute("UPDATE accounts SET handle = ?2 WHERE id = ?1", params![id, handle])?;
    Ok(())
}

/// Whether nobody has this handle, and it is not kept for somebody. `but`: the account that wants it.
pub fn handle_is_free(tx: &Transaction, handle: &str, but: Option<i64>, now: Time) -> Result<bool> {
    let sql = "SELECT 1 FROM accounts WHERE handle = ?1 AND id IS DISTINCT FROM CAST(?2 AS BIGINT)
               UNION ALL SELECT 1 FROM old_handles WHERE handle = ?1 AND account_id IS DISTINCT FROM ?2 AND until > ?3";
    Ok(!tx.prepare_cached(sql)?.exists(params![handle, but, now.0])?)
}

/// The handles that are kept for an account, each with its last moment, the first to go first.
pub fn old_handles(tx: &Transaction, id: i64, now: Time) -> Result<Vec<(String, Time)>> {
    let sql = "SELECT handle, until FROM old_handles WHERE account_id = ?1 AND until > ?2 ORDER BY until, handle";
    let mut all = tx.prepare_cached(sql)?;
    let one = |r: &Row| Ok((r.get(0)?, Time(r.get(1)?)));
    Ok(all.query_map([id, now.0], one)?.collect::<QueryResult<_>>()?)
}

/// Those that are free again.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_handles(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM old_handles WHERE until <= ?1", [now.0])?;
    Ok(())
}

/// The name that this account starts with in its next workspace.
pub fn set_name(tx: &Transaction, uid: &Uid, name: &str) -> Result<()> {
    tx.execute("UPDATE accounts SET name = ?2 WHERE uid = ?1", params![uid, name])?;
    Ok(())
}

/// Whether this account is one of those who run the server. One that is not there is not.
pub fn is_server_admin(tx: &Transaction, uid: &Uid) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM accounts WHERE uid = ?1 AND server_admin")?.exists([uid])?)
}

pub fn set_server_admin(tx: &Transaction, id: i64, server_admin: bool) -> Result<()> {
    tx.execute("UPDATE accounts SET server_admin = ?2 WHERE id = ?1", params![id, server_admin])?;
    Ok(())
}

/// Whether nobody else runs the server.
pub fn is_last_server_admin(tx: &Transaction, id: i64) -> Result<bool> {
    Ok(!tx.prepare_cached("SELECT 1 FROM accounts WHERE server_admin AND id <> ?1")?.exists([id])?)
}

/// The number of the account with this handle.
pub fn account_with(tx: &Transaction, handle: &str) -> Result<Option<i64>> {
    let sql = "SELECT id FROM accounts WHERE handle = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([handle], |r| r.get(0)).optional()?)
}

/// Whose account is connected with this one at the login provider.
pub fn account_at(tx: &Transaction, who: &Identity) -> Result<Option<i64>> {
    let sql = "SELECT id FROM accounts WHERE issuer = ?1 AND subject = ?2";
    Ok(tx.prepare_cached(sql)?.query_row([&who.issuer, &who.subject], |r| r.get(0)).optional()?)
}

/// The login provider that this account is connected with, if any.
pub fn connected_to(tx: &Transaction, id: i64) -> Result<Option<String>> {
    Ok(tx.prepare_cached("SELECT issuer FROM accounts WHERE id = ?1")?.query_row([id], |r| r.get(0))?)
}

/// From now on that one signs in to this account. One account at a time has it.
pub fn connect_to_provider(tx: &Transaction, id: i64, who: &Identity) -> Result<()> {
    if account_at(tx, who)?.is_some_and(|other| other != id) {
        return Err(ApiError::new(ErrorCode::Conflict, "Another account here is connected with this one.").into());
    }
    let sql = "UPDATE accounts SET issuer = ?2, subject = ?3 WHERE id = ?1";
    tx.execute(sql, params![id, who.issuer, who.subject])?;
    Ok(())
}

pub fn disconnect_from_provider(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("UPDATE accounts SET issuer = NULL, subject = NULL WHERE id = ?1", [id])?;
    Ok(())
}

/// Whether anyone has an account: then moot is set up.
pub fn has_accounts(tx: &Transaction) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM accounts)", [], |r| r.get(0))?)
}

// shortcut: reads every account, look up only those that a workspace asks for when a server has tens of thousands
pub fn handles(tx: &Transaction, now: Time) -> Result<Handles> {
    let mut all = tx.prepare_cached("SELECT uid, handle, id FROM accounts")?;
    let mut rows = all.query([])?;
    let mut handles = Handles::default();
    while let Some(row) = rows.next()? {
        let uid = row.get(0)?;
        handles.of.insert(uid, row.get(1)?);
        handles.ids.insert(uid, row.get(2)?);
    }
    let mut kept = tx.prepare_cached("SELECT handle FROM old_handles WHERE until > ?1")?;
    handles.kept = kept.query_map([now.0], |r| r.get(0))?.collect::<QueryResult<_>>()?;
    Ok(handles)
}

/// `hash` is that of the cookie's value: see [`crate::secrets::hash`]. `passkey`: the one that was shown.
pub fn add_session(
    tx: &Transaction,
    account_id: i64,
    hash: &[u8; 32],
    passkey: Option<i64>,
    user_agent: &str,
    now: Time,
) -> Result<i64> {
    Ok(tx.query_row(
        "INSERT INTO sessions (account_id, hash, passkey_id, verified_at, user_agent, created_at, last_used_at)
         VALUES (?1, ?2, ?3, ?5, ?4, ?5, ?5) RETURNING id",
        params![account_id, hash, passkey, user_agent, now.0],
        |r| r.get(0),
    )?)
}

/// Gives a session another secret, because a passkey or a link was shown in it. Its id stays. `false`: it has ended.
pub fn renew_session(tx: &Transaction, id: i64, hash: &[u8; 32], passkey: Option<i64>, now: Time) -> Result<bool> {
    let sql = "UPDATE sessions SET hash = ?2, passkey_id = ?3, verified_at = ?4, last_used_at = ?4
               WHERE id = ?1 AND last_used_at > ?5";
    Ok(tx.execute(sql, params![id, hash, passkey, now.0, now.0 - SESSION])? > 0)
}

/// Says of the session with this secret when its person was last asked who they are.
pub fn set_verified_at(tx: &Transaction, hash: &[u8; 32], at: Time) -> Result<()> {
    tx.execute("UPDATE sessions SET verified_at = ?2 WHERE hash = ?1", params![hash, at.0])?;
    Ok(())
}

/// Whose session this is, while it works.
pub fn session(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<Option<SignedIn>> {
    let sql = "SELECT a.id, a.uid, a.server_admin, s.id, s.last_used_at, s.verified_at, s.passkey_id, s.hash
               FROM sessions s JOIN accounts a ON a.id = s.account_id WHERE s.hash = ?1 AND s.last_used_at > ?2";
    let signed_in = |r: &Row| {
        Ok(SignedIn {
            id: r.get(0)?,
            uid: r.get(1)?,
            server_admin: r.get(2)?,
            with: With::Session(OpenSession { id: r.get(3)?, verified_at: Time(r.get(5)?), passkey: r.get(6)? }),
            used_at: Some(Time(r.get(4)?)),
            hash: r.get(7)?,
        })
    };
    Ok(tx.prepare_cached(sql)?.query_row(params![hash, now.0 - SESSION], signed_in).optional()?)
}

/// The hash of the secret that this session has now, while it works.
pub fn session_hash(tx: &Transaction, session: i64, now: Time) -> Result<Option<[u8; 32]>> {
    let sql = "SELECT hash FROM sessions WHERE id = ?1 AND last_used_at > ?2";
    Ok(tx.prepare_cached(sql)?.query_row([session, now.0 - SESSION], |r| r.get(0)).optional()?)
}

/// Whether this session still works.
pub fn still_signed_in(tx: &Transaction, session: i64, now: Time) -> Result<bool> {
    let sql = "SELECT 1 FROM sessions WHERE id = ?1 AND last_used_at > ?2";
    Ok(tx.prepare_cached(sql)?.exists([session, now.0 - SESSION])?)
}

/// Recheck distinct presence sources in one indexed lookup per batch on a Worker wake.
#[cfg(target_arch = "wasm32")]
pub fn present_sessions(tx: &Transaction, sessions: &[i64], now: Time) -> Result<Vec<i64>> {
    let mut found = Vec::new();
    let mut active = tx.prepare_cached(
        "SELECT id FROM sessions WHERE id IN (SELECT value FROM json_each(?1)) AND last_used_at > ?2",
    )?;
    for batch in sessions.chunks(64) {
        let values = params![serde_json::to_string(batch)?, now.0 - SESSION];
        found.extend(active.query_map(values, |row| row.get::<_, i64>(0))?.collect::<QueryResult<Vec<_>>>()?);
    }
    Ok(found)
}

/// Note use at most once per hour. A session can expire between admission and this write.
pub fn use_session(tx: &Transaction, id: i64, now: Time, before: Time) -> Result<bool> {
    let sql = "UPDATE sessions SET last_used_at = ?2 WHERE id = ?1 AND last_used_at <= ?3 AND last_used_at > ?4";
    Ok(tx.execute(sql, [id, now.0, before.0, now.0 - SESSION])? > 0)
}

pub fn end_session(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(())
}

/// Ends every session of an account but this one.
pub fn end_other_sessions(tx: &Transaction, account_id: i64, but: i64) -> Result<()> {
    tx.execute("DELETE FROM sessions WHERE account_id = ?1 AND id <> ?2", [account_id, but])?;
    Ok(())
}

/// Those of whoever asks that still work, last used first.
pub fn sessions(tx: &Transaction, me: &SignedIn, now: Time) -> Result<Vec<Session>> {
    let sql = "SELECT id, user_agent, passkey_id, created_at, last_used_at FROM sessions
               WHERE account_id = ?1 AND last_used_at > ?2 ORDER BY last_used_at DESC, id DESC";
    let one = |r: &Row| {
        let id = r.get(0)?;
        Ok(Session {
            id,
            user_agent: r.get(1)?,
            passkey_id: r.get(2)?,
            created_at: Time(r.get(3)?),
            last_used_at: Time(r.get(4)?),
            current: me.session_id() == Some(id),
        })
    };
    Ok(tx.prepare_cached(sql)?.query_map([me.id, now.0 - SESSION], one)?.collect::<QueryResult<_>>()?)
}

/// Ends the sessions that one account has too many, those that were used longest ago.
pub fn end_old_sessions(tx: &Transaction, account_id: i64, out: &mut super::Out) -> Result<()> {
    let sql = "DELETE FROM sessions WHERE account_id = ?1 AND id NOT IN (
           SELECT id FROM sessions WHERE account_id = ?1 ORDER BY last_used_at DESC, id DESC LIMIT ?2)";
    let values = params![account_id, SESSIONS];
    #[cfg(not(target_arch = "wasm32"))]
    let ended = tx.execute(sql, values)? > 0;
    #[cfg(target_arch = "wasm32")]
    let ended = {
        let sql = format!("{sql} RETURNING id");
        let ids = tx.prepare_cached(&sql)?.query_map(values, |row| row.get(0))?.collect::<QueryResult<Vec<i64>>>()?;
        let ended = !ids.is_empty();
        out.trimmed.extend(ids);
        ended
    };
    if ended {
        out.check.push(account_id);
    }
    Ok(())
}

/// Those that nobody can use any more: see [`session`].
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_sessions(tx: &Transaction, now: Time) -> Result<i64> {
    Ok(tx.execute("DELETE FROM sessions WHERE last_used_at <= ?1", [now.0 - SESSION])? as i64)
}

/// Makes the setup link with this token the one that works. `hash` is that of the token: see [`crate::secrets::hash`].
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

/// Makes this the one sign-in link of an account, and says until when it works. `hash` is that of its token. `made_by`: nobody
/// when it was made on the server itself. `for_program`: a token asked for it.
pub fn add_sign_in_link(
    tx: &Transaction,
    account_id: i64,
    made_by: Option<i64>,
    for_program: bool,
    hash: &[u8; 32],
    now: Time,
) -> Result<Time> {
    let expires_at = Time(now.0 + if for_program { LINK_FOR_PROGRAM } else { LINK });
    tx.execute("DELETE FROM links WHERE kind = 'sign_in' AND account_id = ?1", [account_id])?;
    tx.execute(
        "INSERT INTO links (kind, hash, account_id, made_by, created_at, expires_at)
         VALUES ('sign_in', ?1, ?2, ?3, ?4, ?5)",
        params![hash, account_id, made_by, now.0, expires_at.0],
    )?;
    Ok(expires_at)
}

/// The one that signs this account in, and those that it made for others: a session that has ended leaves no way back in.
pub fn remove_sign_in_links_of(tx: &Transaction, account_id: i64) -> Result<()> {
    tx.execute("DELETE FROM links WHERE kind = 'sign_in' AND (account_id = ?1 OR made_by = ?1)", [account_id])?;
    Ok(())
}

/// Every one of the server, whoever made it and for whom.
pub fn remove_sign_in_links(tx: &Transaction) -> Result<()> {
    tx.execute("DELETE FROM links WHERE kind = 'sign_in'", [])?;
    Ok(())
}

/// Whom the link with this token signs in. After this it is gone.
pub fn use_sign_in_link(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<i64> {
    let sql = "DELETE FROM links WHERE kind = 'sign_in' AND hash = ?1 RETURNING account_id, expires_at";
    let link = tx.prepare_cached(sql)?.query_row([hash], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?))).optional()?;
    let (account_id, expires_at) = link.ok_or_else(|| ApiError::new(ErrorCode::NotFound, "This link doesn’t work."))?;
    if expires_at <= now.0 {
        return Err(ApiError::new(ErrorCode::Gone, "This link has ended.").into());
    }
    Ok(account_id)
}

/// Those that nobody can use any more.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_links(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM links WHERE expires_at <= ?1", [now.0])?;
    Ok(())
}
