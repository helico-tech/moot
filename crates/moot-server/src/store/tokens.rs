use moot_api::{ApiError, ErrorCode, May, Role, Time, Token};

use super::people::role_of;
use super::{
    Error, OptionalExtension, QueryResult, Result, Row, Transaction,
    bind::{comparison, params},
    is_deactivated,
};
use crate::auth::{self, Caller, Key};

/// How long that of a person works after its last use: 90 days, as a session. That of a bot stays: a program can run once in a quarter.
pub(super) const UNUSED: i64 = 90 * 86_400_000;

/// Whether token `t` of user `u` works. `?2`: 90 days ago. That of a bot does for as long as whoever made it is an active admin:
/// they know the secret.
const WORKS: &str = "CASE u.kind WHEN 'human' THEN coalesce(t.last_used_at, t.created_at) > ?2 ELSE EXISTS (
    SELECT 1 FROM users maker WHERE maker.id = t.created_by AND maker.role <> 'member' AND maker.deactivated_at IS NULL) END";

/// What token `t` may do at `?1` (now). Its days are over at `manage_until`, and then it can write.
pub(super) const MAY: &str = "CASE WHEN t.may = 'manage' AND t.manage_until <= ?1 THEN 'write' ELSE t.may END";

/// What a `Token` is made from, in the order `token_of` reads it. `?3`: the one that they ask with.
const TOKEN: &str = "t.id, t.user_id, t.name, t.created_by, t.created_at, t.last_used_at, t.manage_until,
    t.id IS NOT DISTINCT FROM CAST(?3 AS BIGINT)";

fn token_of(r: &Row) -> QueryResult<Token> {
    let may = may_of(&r.text(8)?);
    Ok(Token {
        id: r.get(0)?,
        user_id: r.get(1)?,
        name: r.get(2)?,
        may,
        manage_until: r.get::<_, Option<i64>>(6)?.filter(|_| may == May::Manage).map(Time),
        created_by: r.get(3)?,
        created_at: Time(r.get(4)?),
        last_used_at: r.get::<_, Option<i64>>(5)?.map(Time),
        // That is not in the database.
        last_hour: 0,
        current: r.get(7)?,
    })
}

pub(super) fn may_text(may: May) -> &'static str {
    match may {
        May::Read => "read",
        May::Write => "write",
        May::Manage => "manage",
    }
}

pub(super) fn may_of(text: &str) -> May {
    match text {
        "manage" => May::Manage,
        "write" => May::Write,
        _ => May::Read,
    }
}

pub struct NewToken<'a> {
    /// Whom it acts as.
    pub user_id: i64,
    pub name: &'a str,
    /// That of the whole token, `moot_` included.
    pub hash: &'a [u8; 32],
    pub may: May,
    /// For one that may manage.
    pub manage_until: Option<Time>,
    pub created_by: i64,
}

pub fn add_token(tx: &Transaction, new: &NewToken, now: Time) -> Result<i64> {
    let NewToken { user_id, name, hash, may, manage_until, created_by } = new;
    Ok(tx.query_row(
        "INSERT INTO tokens (user_id, name, hash, may, manage_until, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) RETURNING id",
        params![user_id, name, hash, may_text(*may), manage_until.map(|at| at.0), created_by, now.0],
        |r| r.get(0),
    )?)
}

/// How somebody looks at tokens.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub now: Time,
    /// The token that they ask with.
    pub mine: Option<i64>,
}

/// Those of one person or bot that work, the oldest first. One of a bot is there too when whoever made it is no admin any more.
pub fn tokens_of(tx: &Transaction, user_id: i64, at: View) -> Result<Vec<Token>> {
    let sql = format!(
        "SELECT {TOKEN}, {MAY} FROM tokens t JOIN users u ON u.id = t.user_id
         WHERE t.user_id = ?4 AND (u.kind = 'bot' OR {WORKS}) ORDER BY t.id"
    );
    let mut all = tx.prepare_cached(&sql)?;
    let values = params![at.now.0, at.now.0 - UNUSED, at.mine, user_id];
    Ok(all.query_map(values, token_of)?.collect::<QueryResult<_>>()?)
}

pub fn token(tx: &Transaction, id: i64, at: View) -> Result<Token> {
    let sql = format!("SELECT {TOKEN}, {MAY} FROM tokens t WHERE t.id = CAST(?2 AS BIGINT)");
    let values = params![at.now.0, comparison(id), at.mine];
    tx.prepare_cached(&sql)?.query_row(values, token_of).optional()?.ok_or_else(no_token)
}

/// Also for one that belongs to somebody else.
pub fn no_token() -> Error {
    ApiError::new(ErrorCode::NotFound, "That token doesn’t exist.").into()
}

/// From here on it lets nobody in.
pub fn remove_token(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM tokens WHERE id = ?1", [id])?;
    Ok(())
}

/// Confirmation and compensation both bind the exact credential handed to this workspace.
#[cfg(target_arch = "wasm32")]
pub fn check_new_token(tx: &Transaction, id: i64, hash: &[u8; 32]) -> Result<()> {
    if !tx.prepare_cached("SELECT 1 FROM tokens WHERE id = ?1 AND hash = ?2")?.exists(params![id, hash])? {
        return Err(no_token());
    }
    Ok(())
}

/// The person who asked must still be able to manage when the reply reaches Server.
/// Even if the maximum manage_days changes, the idle limit still applies.
#[cfg(target_arch = "wasm32")]
pub fn management_deadline(tx: &Transaction, id: i64, now: Time) -> Result<Option<Time>> {
    let key = token(tx, id, View { now, mine: None })?;
    let idle = key.last_used_at.unwrap_or(key.created_at).0.checked_add(UNUSED);
    Ok(key.manage_until.zip(idle).map(|(until, idle)| Time(until.0.min(idle))))
}

#[cfg(target_arch = "wasm32")]
pub fn undo_unissued_token(tx: &Transaction, id: i64, hash: &[u8; 32]) -> Result<()> {
    check_new_token(tx, id, hash)?;
    undo_new_token(tx, id)
}

/// Only when the session ended before the secret could be issued. Token ids are never used twice.
pub(crate) fn undo_new_token(tx: &Transaction, id: i64) -> Result<()> {
    remove_token(tx, id)?;
    tx.execute("DELETE FROM actions WHERE op = 'token.create' AND target_id = ?1", [id])?;
    Ok(())
}

/// Takes away the tokens of somebody, and those that they made for bots: they know the secrets. Gives whom those acted as.
pub fn remove_tokens(tx: &Transaction, user_id: i64) -> Result<Vec<i64>> {
    delete_tokens(tx, "user_id = ?1 OR created_by = ?1", user_id)
}

/// The same for those of the bots only.
pub fn remove_tokens_for_bots(tx: &Transaction, user_id: i64) -> Result<Vec<i64>> {
    delete_tokens(tx, "created_by = ?1 AND user_id <> ?1", user_id)
}

fn delete_tokens(tx: &Transaction, which: &str, user_id: i64) -> Result<Vec<i64>> {
    let sql = format!("DELETE FROM tokens WHERE {which} RETURNING user_id");
    let mut delete = tx.prepare(&sql)?;
    Ok(delete.query_map([user_id], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// A delayed hourly touch must not revive an expired human token. Bots have no idle limit.
pub fn use_token(tx: &Transaction, id: i64, now: Time, before: Time) -> Result<()> {
    let sql = "UPDATE tokens SET last_used_at = ?2 WHERE id = ?1 AND coalesce(last_used_at, 0) <= ?3
               AND (coalesce(last_used_at, created_at) > ?4 OR EXISTS (
                   SELECT 1 FROM users WHERE id = tokens.user_id AND kind = 'bot'))";
    tx.execute(sql, [id, now.0, before.0, now.0 - UNUSED])?;
    Ok(())
}

/// From here on their tokens can write, and not manage: they have another role, and gave these away with the old one.
pub fn forget_manage(tx: &Transaction, user_id: i64) -> Result<()> {
    let sql = "UPDATE tokens SET may = 'write', manage_until = NULL WHERE user_id = ?1 AND may = 'manage'";
    tx.execute(sql, [user_id])?;
    Ok(())
}

/// After an interrupted role change, do not infer a downgrade from the role alone.
#[cfg(target_arch = "wasm32")]
pub fn has_manage_token(tx: &Transaction, user_id: i64) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM tokens WHERE user_id = ?1 AND may = 'manage' LIMIT 1")?.exists([user_id])?)
}

/// Those of people that nobody used for so long that they stopped working.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_tokens(tx: &Transaction, now: Time) -> Result<()> {
    let sql = "DELETE FROM tokens WHERE coalesce(last_used_at, created_at) <= ?1
               AND user_id IN (SELECT id FROM users WHERE kind = 'human')";
    tx.execute(sql, [now.0 - UNUSED])?;
    Ok(())
}

/// Whom this token acts as, while it works. `workspace` is the id of the one that this is the database of, and `page` where one makes
/// another one.
pub fn token_caller(
    tx: &Transaction,
    workspace: i64,
    page: Option<&str>,
    hash: &[u8; 32],
    now: Time,
) -> Result<Option<Caller>> {
    let sql = format!(
        "SELECT u.id, u.role, u.kind, t.id, t.last_used_at, {MAY} FROM tokens t JOIN users u ON u.id = t.user_id
         WHERE t.hash = ?3 AND u.deactivated_at IS NULL AND {WORKS}"
    );
    let caller = |r: &Row| {
        let used_at = r.get::<_, Option<i64>>(4)?.map(Time);
        let (person, may) = (role_of(&r.text(1)?), may_of(&r.text(5)?));
        Ok(Caller {
            is_bot: r.text(2)? == "bot",
            page: page.map(Into::into),
            ..Caller::new(r.get(0)?, workspace, person, Key::Token(r.get(3)?), may, used_at)
        })
    };
    let values = params![now.0, now.0 - UNUSED, hash];
    Ok(tx.prepare_cached(&sql)?.query_row(values, caller).optional()?)
}

/// A hibernating socket keeps an id, not a credential. Token ids are never reused. Distinguish
/// a token that has ended from one that has not been used before.
#[cfg(target_arch = "wasm32")]
pub fn listening(tx: &Transaction, id: i64, user: i64, now: Time) -> Result<Option<Option<Time>>> {
    let sql = format!(
        "SELECT t.last_used_at FROM tokens t JOIN users u ON u.id = t.user_id
        WHERE t.id = ?1 AND t.user_id = ?3 AND u.deactivated_at IS NULL AND {WORKS}"
    );
    Ok(tx
        .prepare_cached(&sql)?
        .query_row(params![id, now.0 - UNUSED, user], |r| Ok(r.get::<_, Option<i64>>(0)?.map(Time)))
        .optional()?)
}

/// Whether this token is still there, and works.
pub fn still_has_token(tx: &Transaction, id: i64, now: Time) -> Result<bool> {
    let sql = format!("SELECT 1 FROM tokens t JOIN users u ON u.id = t.user_id WHERE t.id = ?1 AND {WORKS}");
    Ok(tx.prepare_cached(&sql)?.exists(params![id, now.0 - UNUSED])?)
}

/// What whoever asks may do by now: the smaller one of what the person and the token may. Looked up in the transaction that depends on it,
/// because their role, their place and their token can have changed since they were let in. The only place that does this.
pub fn rights(tx: &Transaction, caller: &Caller, now: Time) -> Result<Caller> {
    if is_deactivated(tx, caller.id)? {
        return Err(auth::no_workspace().into());
    }
    let sql = "SELECT role FROM users WHERE id = ?1";
    let person: Role = tx.prepare_cached(sql)?.query_row([caller.id], |r| Ok(role_of(&r.text(0)?)))?;
    let may = match caller.key {
        Key::Session(_) => May::Manage,
        Key::Token(id) => {
            let sql = format!("SELECT {MAY} FROM tokens t WHERE t.id = ?2");
            let values = params![now.0, id];
            let may = tx.prepare_cached(&sql)?.query_row(values, |r| Ok(may_of(&r.text(0)?))).optional()?;
            may.ok_or_else(auth::sign_in_first)?
        }
    };
    let now_is = Caller::new(caller.id, caller.workspace, person, caller.key, may, caller.used_at);
    Ok(Caller { is_bot: caller.is_bot, page: caller.page.clone(), ..now_is })
}
