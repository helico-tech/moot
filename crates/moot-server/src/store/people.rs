use std::collections::HashSet;

use moot_api::{ApiError, DemoPerson, ErrorCode, Me, Notify, Role, Time, User, UserKind, UserRef};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::{Handles, Result, Uid, files::file_url, id_in};
use crate::auth::{Caller, Key};
use crate::text;

pub struct NewUser<'a> {
    /// Whose user it is. A bot has none.
    pub account: Option<Uid>,
    pub handle: &'a str,
    pub name: &'a str,
    pub role: Role,
}

pub fn add_user(tx: &Transaction, user: &NewUser, now: Time) -> Result<i64> {
    let kind = if user.account.is_some() { "human" } else { "bot" };
    tx.execute(
        "INSERT INTO users (account, kind, handle, name, role, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![user.account, kind, user.handle, user.name, role_text(user.role), now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

/// What a `User` is made from, in the order `user_of` reads it.
const USER: &str = "id, kind, handle, name, role, status, created_at, deactivated_at, avatar_file_id,
    (SELECT name FROM files WHERE id = avatar_file_id), (SELECT address FROM workspace)";

fn user_of(r: &Row) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        kind: if r.get_ref(1)?.as_str()? == "bot" { UserKind::Bot } else { UserKind::Human },
        handle: r.get(2)?,
        name: r.get(3)?,
        role: role_of(r.get_ref(4)?.as_str()?),
        status: r.get(5)?,
        avatar_url: r
            .get::<_, Option<i64>>(8)?
            .zip(r.get::<_, Option<String>>(9)?)
            .map(|(id, name)| Ok::<_, rusqlite::Error>(file_url(r.get_ref(10)?.as_str()?, id, &name)))
            .transpose()?,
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
        .query_row([user_id], |r| Ok(Me { user: user_of(r)?, notify: notify_of(r.get_ref(11)?.as_str()?) }))?)
}

fn notify_of(text: &str) -> Notify {
    match text {
        "all" => Notify::All,
        "none" => Notify::None,
        _ => Notify::Mentions,
    }
}

fn notify_text(notify: Notify) -> &'static str {
    match notify {
        Notify::All => "all",
        Notify::Mentions => "mentions",
        Notify::None => "none",
    }
}

/// The people of the workspace, bots left out: which account each belongs to, their handle, and whether they are active.
pub fn people(tx: &Transaction) -> Result<Vec<(Uid, String, bool)>> {
    let sql = "SELECT account, handle, deactivated_at IS NULL FROM users WHERE account IS NOT NULL ORDER BY id";
    let mut all = tx.prepare_cached(sql)?;
    Ok(all.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// Who has to get another handle, so that each person has that of their account, and nobody has the one of somebody who is
/// `coming`: contract.md, section 2, "Accounts and users". A bot, and somebody whose account is not there, gives way.
pub fn handle_changes(tx: &Transaction, accounts: &Handles, coming: Option<&str>) -> Result<Vec<(i64, String)>> {
    let mut all = tx.prepare_cached("SELECT id, account, handle FROM users ORDER BY id")?;
    let all = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let all = all.collect::<rusqlite::Result<Vec<(i64, Option<Uid>, String)>>>()?;
    let theirs = |account: &Option<Uid>| account.and_then(|uid| accounts.get(&uid));

    let people = all.iter().filter_map(|(_, account, _)| theirs(account));
    let people: HashSet<&str> = people.map(String::as_str).chain(coming).collect();
    // Every handle that is not free: those of before too, so that nobody gets the old one of somebody else.
    let mut taken: HashSet<String> =
        accounts.values().chain(all.iter().map(|(_, _, handle)| handle)).cloned().collect();
    let mut changes = Vec::new();
    for (id, account, handle) in &all {
        let next = match theirs(account) {
            Some(own) => own.clone(),
            None if people.contains(handle.as_str()) => {
                // As many as there are handles, and one more: one of them is free.
                let mut other = (2..).map(|n| text::numbered(handle, n));
                other.find(|next| !taken.contains(next)).unwrap_or_default()
            }
            None => continue,
        };
        if next != *handle {
            taken.insert(next.clone());
            changes.push((*id, next));
        }
    }
    Ok(changes)
}

/// Gives these users these handles, also when they have each other's.
pub fn set_handles(tx: &Transaction, changes: &[(i64, String)]) -> Result<()> {
    // No handle has a question mark in it.
    let mut out_of_the_way = tx.prepare_cached("UPDATE users SET handle = '?' || id WHERE id = ?1")?;
    for (id, _) in changes {
        out_of_the_way.execute([id])?;
    }
    let mut set = tx.prepare_cached("UPDATE users SET handle = ?2 WHERE id = ?1")?;
    for (id, handle) in changes {
        set.execute(params![id, handle])?;
    }
    Ok(())
}

/// What somebody can change about themselves, but for their picture: that is [`super::set_avatar`].
pub fn set_profile(tx: &Transaction, me: &Me) -> Result<()> {
    let Me { user: User { id, name, handle, status, .. }, notify } = me;
    let sql = "UPDATE users SET name = ?2, handle = ?3, status = ?4, notify = ?5 WHERE id = ?1";
    tx.execute(sql, params![id, name, handle, status, notify_text(*notify)])?;
    Ok(())
}

/// Whether somebody here has this handle, a bot and the deactivated too. `but`: who may have it.
pub fn is_handle_taken(tx: &Transaction, handle: &str, but: Option<i64>) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM users WHERE handle = ?1 AND id IS NOT ?2")?.exists(params![handle, but])?)
}

/// Whose user this is. A bot has no account.
pub fn uid_of(tx: &Transaction, user_id: i64) -> Result<Option<Uid>> {
    Ok(tx.prepare_cached("SELECT account FROM users WHERE id = ?1")?.query_row([user_id], |r| r.get(0))?)
}

/// From here on this workspace does not exist for them, and nothing of it reaches their devices.
pub fn deactivate(tx: &Transaction, user_id: i64, now: Time) -> Result<()> {
    super::push::remove_subscriptions_of(tx, user_id)?;
    tx.execute("UPDATE users SET deactivated_at = ?2 WHERE id = ?1", params![user_id, now.0])?;
    Ok(())
}

/// They are in it again, as they were.
pub fn reactivate(tx: &Transaction, user_id: i64) -> Result<()> {
    tx.execute("UPDATE users SET deactivated_at = NULL WHERE id = ?1", [user_id])?;
    Ok(())
}

pub fn set_role(tx: &Transaction, user_id: i64, role: Role) -> Result<()> {
    tx.execute("UPDATE users SET role = ?2 WHERE id = ?1", params![user_id, role_text(role)])?;
    Ok(())
}

/// Whether there is no other owner who is active.
pub fn is_last_owner(tx: &Transaction, user_id: i64) -> Result<bool> {
    let sql = "SELECT 1 FROM users WHERE role = 'owner' AND deactivated_at IS NULL AND id <> ?1";
    Ok(!tx.prepare_cached(sql)?.exists([user_id])?)
}

pub fn is_deactivated(tx: &Transaction, user_id: i64) -> Result<bool> {
    let sql = "SELECT 1 FROM users WHERE id = ?1 AND deactivated_at IS NOT NULL";
    Ok(tx.prepare_cached(sql)?.exists([user_id])?)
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

/// The id and the role that an account has here. `None`: it is not in this workspace, or not any more.
pub fn user_of_account(tx: &Transaction, uid: &Uid) -> Result<Option<(i64, Role)>> {
    let sql = "SELECT id, role FROM users WHERE account = ?1 AND deactivated_at IS NULL";
    let user = |r: &Row| Ok((r.get(0)?, role_of(r.get_ref(1)?.as_str()?)));
    Ok(tx.prepare_cached(sql)?.query_row([uid], user).optional()?)
}

/// The id that an account has or had here, and whether it is in this workspace now.
pub fn known_here(tx: &Transaction, uid: &Uid) -> Result<Option<(i64, bool)>> {
    let sql = "SELECT id, deactivated_at IS NULL FROM users WHERE account = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([uid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// Everybody who has an account and is in this workspace, for the page of the demo that asks who to be.
pub fn demo_people(tx: &Transaction) -> Result<Vec<DemoPerson>> {
    let sql = "SELECT id, handle, name, role FROM users
               WHERE account IS NOT NULL AND deactivated_at IS NULL ORDER BY id";
    let mut all = tx.prepare_cached(sql)?;
    let person = |r: &Row| {
        let role = role_of(r.get_ref(3)?.as_str()?);
        Ok(DemoPerson { id: r.get(0)?, handle: r.get(1)?, name: r.get(2)?, role })
    };
    Ok(all.query_map([], person)?.collect::<rusqlite::Result<_>>()?)
}

/// Whether token `t` of user `u` works. That of a bot does for as long as whoever made it is an active admin: they know the secret.
const WORKS: &str = "(u.kind = 'human' OR EXISTS (
    SELECT 1 FROM users maker WHERE maker.id = t.created_by AND maker.role <> 'member' AND maker.deactivated_at IS NULL))";

/// Whom this token acts as, while it works.
/// `workspace` is the id of the one that this is the database of.
pub fn token_caller(tx: &Transaction, workspace: i64, hash: &[u8; 32]) -> Result<Option<Caller>> {
    let sql = format!(
        "SELECT u.id, u.role, t.id, t.last_used_at FROM tokens t JOIN users u ON u.id = t.user_id
         WHERE t.hash = ?1 AND u.deactivated_at IS NULL AND {WORKS}"
    );
    let caller = |r: &Row| {
        let used_at = r.get::<_, Option<i64>>(3)?.map(Time);
        Ok(Caller {
            id: r.get(0)?,
            workspace,
            role: role_of(r.get_ref(1)?.as_str()?),
            key: Key::Token(r.get(2)?),
            used_at,
        })
    };
    Ok(tx.prepare_cached(&sql)?.query_row([hash], caller).optional()?)
}

/// Whether this token is still there, and works.
pub fn still_has_token(tx: &Transaction, id: i64) -> Result<bool> {
    let sql = format!("SELECT 1 FROM tokens t JOIN users u ON u.id = t.user_id WHERE t.id = ?1 AND {WORKS}");
    Ok(tx.prepare_cached(&sql)?.exists([id])?)
}

fn role_text(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

fn role_of(text: &str) -> Role {
    match text {
        "owner" => Role::Owner,
        "admin" => Role::Admin,
        _ => Role::Member,
    }
}
