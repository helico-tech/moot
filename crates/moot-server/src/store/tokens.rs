use moot_api::{ApiError, ErrorCode, May, Role, Time, Token};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::people::role_of;
use super::{Error, Result, is_deactivated};
use crate::auth::{self, Caller, Key};

/// How long that of a person works after its last use: 90 days, as a session. That of a bot stays: a program can run once in a quarter.
pub(super) const UNUSED: i64 = 90 * 86_400_000;

/// Whether token `t` of user `u` works. `:since`: 90 days ago. That of a bot does for as long as whoever made it is an active admin:
/// they know the secret.
const WORKS: &str = "CASE u.kind WHEN 'human' THEN ifnull(t.last_used_at, t.created_at) > :since ELSE EXISTS (
    SELECT 1 FROM users maker WHERE maker.id = t.created_by AND maker.role <> 'member' AND maker.deactivated_at IS NULL) END";

/// What token `t` may do at `:now`. Its days are over at `manage_until`, and then it can write.
pub(super) const MAY: &str = "CASE WHEN t.may = 'manage' AND t.manage_until <= :now THEN 'write' ELSE t.may END";

/// What a `Token` is made from, in the order `token_of` reads it. `:mine`: the one that they ask with.
const TOKEN: &str =
    "t.id, t.user_id, t.name, t.created_by, t.created_at, t.last_used_at, t.manage_until, t.id IS :mine";

fn token_of(r: &Row) -> rusqlite::Result<Token> {
    let may = may_of(r.get_ref(8)?.as_str()?);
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
    tx.execute(
        "INSERT INTO tokens (user_id, name, hash, may, manage_until, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![user_id, name, hash, may_text(*may), manage_until.map(|at| at.0), created_by, now.0],
    )?;
    Ok(tx.last_insert_rowid())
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
         WHERE t.user_id = :user AND (u.kind = 'bot' OR {WORKS}) ORDER BY t.id"
    );
    let mut all = tx.prepare_cached(&sql)?;
    let named =
        rusqlite::named_params! { ":user": user_id, ":now": at.now.0, ":since": at.now.0 - UNUSED, ":mine": at.mine };
    Ok(all.query_map(named, token_of)?.collect::<rusqlite::Result<_>>()?)
}

pub fn token(tx: &Transaction, id: i64, at: View) -> Result<Token> {
    let sql = format!("SELECT {TOKEN}, {MAY} FROM tokens t WHERE t.id = :id");
    let named = rusqlite::named_params! { ":id": id, ":now": at.now.0, ":mine": at.mine };
    tx.prepare_cached(&sql)?.query_row(named, token_of).optional()?.ok_or_else(no_token)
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
    let mut delete = tx.prepare(&format!("DELETE FROM tokens WHERE {which} RETURNING user_id"))?;
    Ok(delete.query_map([user_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// Notes that this token is used now, unless it was after `before`.
pub fn use_token(tx: &Transaction, id: i64, now: Time, before: Time) -> Result<()> {
    let sql = "UPDATE tokens SET last_used_at = ?2 WHERE id = ?1 AND ifnull(last_used_at, 0) <= ?3";
    tx.execute(sql, [id, now.0, before.0])?;
    Ok(())
}

/// From here on their tokens can write, and not manage: they have another role, and gave these away with the old one.
pub fn forget_manage(tx: &Transaction, user_id: i64) -> Result<()> {
    let sql = "UPDATE tokens SET may = 'write', manage_until = NULL WHERE user_id = ?1 AND may = 'manage'";
    tx.execute(sql, [user_id])?;
    Ok(())
}

/// Those of people that nobody used for so long that they stopped working.
pub(super) fn remove_old_tokens(tx: &Transaction, now: Time) -> Result<()> {
    let sql = "DELETE FROM tokens WHERE ifnull(last_used_at, created_at) <= ?1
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
         WHERE t.hash = :hash AND u.deactivated_at IS NULL AND {WORKS}"
    );
    let caller = |r: &Row| {
        let used_at = r.get::<_, Option<i64>>(4)?.map(Time);
        let (person, may) = (role_of(r.get_ref(1)?.as_str()?), may_of(r.get_ref(5)?.as_str()?));
        Ok(Caller {
            is_bot: r.get_ref(2)?.as_str()? == "bot",
            page: page.map(Into::into),
            ..Caller::new(r.get(0)?, workspace, person, Key::Token(r.get(3)?), may, used_at)
        })
    };
    let named = rusqlite::named_params! { ":hash": hash, ":now": now.0, ":since": now.0 - UNUSED };
    Ok(tx.prepare_cached(&sql)?.query_row(named, caller).optional()?)
}

/// Whether this token is still there, and works.
pub fn still_has_token(tx: &Transaction, id: i64, now: Time) -> Result<bool> {
    let sql = format!("SELECT 1 FROM tokens t JOIN users u ON u.id = t.user_id WHERE t.id = :id AND {WORKS}");
    Ok(tx.prepare_cached(&sql)?.exists(rusqlite::named_params! { ":id": id, ":since": now.0 - UNUSED })?)
}

/// What whoever asks may do by now: the smaller one of what the person and the token may. Looked up in the transaction that depends on it,
/// because their role, their place and their token can have changed since they were let in. The only place that does this.
pub fn rights(tx: &Transaction, caller: &Caller, now: Time) -> Result<Caller> {
    if is_deactivated(tx, caller.id)? {
        return Err(auth::no_workspace().into());
    }
    let sql = "SELECT role FROM users WHERE id = ?1";
    let person: Role = tx.prepare_cached(sql)?.query_row([caller.id], |r| Ok(role_of(r.get_ref(0)?.as_str()?)))?;
    let may = match caller.key {
        Key::Session(_) => May::Manage,
        Key::Token(id) => {
            let sql = format!("SELECT {MAY} FROM tokens t WHERE t.id = :id");
            let named = rusqlite::named_params! { ":id": id, ":now": now.0 };
            let may = tx.prepare_cached(&sql)?.query_row(named, |r| Ok(may_of(r.get_ref(0)?.as_str()?))).optional()?;
            may.ok_or_else(auth::sign_in_first)?
        }
    };
    let now_is = Caller::new(caller.id, caller.workspace, person, caller.key, may, caller.used_at);
    Ok(Caller { is_bot: caller.is_bot, page: caller.page.clone(), ..now_is })
}
