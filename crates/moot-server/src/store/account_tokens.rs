//! The server's database: the access tokens of the server. contract.md, section 1, "A token of the server". One of a workspace is in the
//! database of that, and in `tokens.rs`.

use moot_api::{AccountToken, May, Time};

use super::tokens::{MAY, UNUSED, View, may_of, may_text, no_token};
use super::{OptionalExtension, QueryResult, Result, Row, Transaction, bind::params};
use crate::auth::{AccountKey, SignedIn, With};

/// Whether token `t` works. `?2`: 90 days ago.
const WORKS: &str = "coalesce(t.last_used_at, t.created_at) > ?2";

/// What an `AccountToken` is made from, in the order `token_of` reads it. `?3`: the one that they ask with.
const TOKEN: &str =
    "t.id, t.name, t.created_at, t.last_used_at, t.manage_until, t.id IS NOT DISTINCT FROM CAST(?3 AS BIGINT)";

fn token_of(r: &Row) -> QueryResult<AccountToken> {
    let may = may_of(&r.text(6)?);
    Ok(AccountToken {
        id: r.get(0)?,
        name: r.get(1)?,
        may,
        manage_until: r.get::<_, Option<i64>>(4)?.filter(|_| may == May::Manage).map(Time),
        created_at: Time(r.get(2)?),
        last_used_at: r.get::<_, Option<i64>>(3)?.map(Time),
        current: r.get(5)?,
    })
}

pub struct NewAccountToken<'a> {
    pub account_id: i64,
    pub name: &'a str,
    /// That of the whole token, `moot_server_` included.
    pub hash: &'a [u8; 32],
    pub may: May,
    /// For one that may manage.
    pub manage_until: Option<Time>,
}

pub fn add_account_token(tx: &Transaction, new: &NewAccountToken, now: Time) -> Result<i64> {
    let NewAccountToken { account_id, name, hash, may, manage_until } = new;
    Ok(tx.query_row(
        "INSERT INTO tokens (account_id, name, hash, may, manage_until, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
        params![account_id, name, hash, may_text(*may), manage_until.map(|at| at.0), now.0],
        |r| r.get(0),
    )?)
}

/// Those of an account that work, the oldest first.
pub fn account_tokens(tx: &Transaction, account_id: i64, at: View) -> Result<Vec<AccountToken>> {
    let sql = format!("SELECT {TOKEN}, {MAY} FROM tokens t WHERE t.account_id = ?4 AND {WORKS} ORDER BY t.id");
    let values = params![at.now.0, at.now.0 - UNUSED, at.mine, account_id];
    Ok(tx.prepare_cached(&sql)?.query_map(values, token_of)?.collect::<QueryResult<_>>()?)
}

/// The one with this id, if it is of this account.
pub fn account_token(tx: &Transaction, account_id: i64, id: i64, at: View) -> Result<AccountToken> {
    account_tokens(tx, account_id, at)?.into_iter().find(|one| one.id == id).ok_or_else(no_token)
}

/// From here on it lets nobody in.
pub fn remove_account_token(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM tokens WHERE id = ?1", [id])?;
    Ok(())
}

/// The same for all of an account: it gave up one of its ways in.
pub fn remove_account_tokens(tx: &Transaction, account_id: i64) -> Result<()> {
    tx.execute("DELETE FROM tokens WHERE account_id = ?1", [account_id])?;
    Ok(())
}

/// Note use at most once an hour, and never revive a token that expired during the request.
pub fn use_account_token(tx: &Transaction, hash: &[u8; 32], now: Time, before: Time) -> Result<()> {
    let sql = "UPDATE tokens SET last_used_at = ?2 WHERE hash = ?1 AND coalesce(last_used_at, 0) <= ?3
               AND coalesce(last_used_at, created_at) > ?4";
    tx.execute(sql, params![hash, now.0, before.0, now.0 - UNUSED])?;
    Ok(())
}

/// From here on the tokens of an account can write, and not manage: it became a server admin, or is none any more.
pub fn forget_account_manage(tx: &Transaction, account_id: i64) -> Result<()> {
    let sql = "UPDATE tokens SET may = 'write', manage_until = NULL WHERE account_id = ?1 AND may = 'manage'";
    tx.execute(sql, [account_id])?;
    Ok(())
}

/// Those that nobody used for so long that they stopped working.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_account_tokens(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM tokens WHERE coalesce(last_used_at, created_at) <= ?1", [now.0 - UNUSED])?;
    Ok(())
}

/// Whose token this is, while it works. `page`: where one makes another one.
pub fn account_of_token(
    tx: &Transaction,
    page: Option<Box<str>>,
    hash: &[u8; 32],
    now: Time,
) -> Result<Option<SignedIn>> {
    let sql = format!(
        "SELECT a.id, a.uid, a.server_admin, t.id, t.last_used_at, {MAY} FROM tokens t JOIN accounts a ON a.id = t.account_id
         WHERE t.hash = ?3 AND {WORKS}"
    );
    let signed_in = |r: &Row| {
        Ok(SignedIn {
            id: r.get(0)?,
            uid: r.get(1)?,
            server_admin: r.get(2)?,
            with: With::Token(AccountKey { id: r.get(3)?, may: may_of(&r.text(5)?), page }),
            used_at: r.get::<_, Option<i64>>(4)?.map(Time),
            hash: *hash,
        })
    };
    let values = params![now.0, now.0 - UNUSED, hash];
    Ok(tx.prepare_cached(&sql)?.query_row(values, signed_in).optional()?)
}
