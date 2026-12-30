use std::collections::HashSet;

use moot_api::{ApiError, DemoPerson, ErrorCode, Me, Notify, Role, Time, User, UserKind, UserRef};

use super::{Handles, OptionalExtension, QueryResult, Result, Row, Transaction, Uid, bind::params, files::file_url};
use crate::{secrets, text};

/// The id in a typed reference. No handle and no name of a channel is digits alone.
pub(super) fn id_in(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.bytes().all(|b| b.is_ascii_digit()) { text.parse().ok() } else { None }
}

pub struct NewUser<'a> {
    /// Whose user it is. A bot has none.
    pub account: Option<Uid>,
    pub handle: &'a str,
    pub name: &'a str,
    pub role: Role,
}

pub fn add_user(tx: &Transaction, user: &NewUser, now: Time) -> Result<i64> {
    let kind = if user.account.is_some() { "human" } else { "bot" };
    let id = tx.query_row(
        "INSERT INTO users (account, kind, handle, name, role, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
        params![user.account, kind, user.handle, user.name, role_text(user.role), now.0],
        |r| r.get(0),
    )?;
    forget_rename(tx, id, user.handle)?;
    Ok(id)
}

/// Reusing a handle must not let an earlier receipt work again when that handle is released.
pub fn forget_rename(tx: &Transaction, id: i64, handle: &str) -> Result<()> {
    let sql = "DELETE FROM bot_renames WHERE bot_id = ?1 OR selector = ?2";
    tx.execute(sql, params![id, secrets::hash(handle)])?;
    Ok(())
}

/// What a `User` is made from, in the order `user_of` reads it.
const USER: &str = "id, kind, handle, name, role, status, created_at, deactivated_at, avatar_file_id,
    (SELECT name FROM files WHERE id = avatar_file_id), (SELECT address FROM workspace)";

fn user_of(r: &Row) -> QueryResult<User> {
    Ok(User {
        id: r.get(0)?,
        kind: if r.text(1)? == "bot" { UserKind::Bot } else { UserKind::Human },
        handle: r.get(2)?,
        name: r.get(3)?,
        role: role_of(&r.text(4)?),
        status: r.get(5)?,
        avatar_url: r
            .get::<_, Option<i64>>(8)?
            .zip(r.get::<_, Option<String>>(9)?)
            .map(|(id, name)| r.text(10).map(|address| file_url(&address, id, &name)))
            .transpose()?,
        created_at: Time(r.get(6)?),
        deactivated_at: r.get::<_, Option<i64>>(7)?.map(Time),
    })
}

/// Everyone who has or had an account and whose id is above `after`, the first `most` of them.
pub fn users(tx: &Transaction, after: i64, most: u32) -> Result<Vec<User>> {
    let sql = format!("SELECT {USER} FROM users WHERE id > CAST(?1 AS BIGINT) ORDER BY id LIMIT ?2");
    let mut all = tx.prepare_cached(&sql)?;
    Ok(all.query_map(params![super::bind::comparison(after), most], user_of)?.collect::<QueryResult<_>>()?)
}

/// Whom somebody means. Everyone may see everyone, the deactivated too.
pub fn user(tx: &Transaction, who: &UserRef) -> Result<User> {
    find_user(tx, who)?.ok_or_else(|| no_user().into())
}

pub fn no_user() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That person doesn’t exist.")
}

pub fn find_user(tx: &Transaction, who: &UserRef) -> Result<Option<User>> {
    let (id, handle) = match who {
        UserRef::Id(id) => (Some(*id), None),
        UserRef::Handle(text) => (id_in(text), text::handle(text).ok()),
    };
    let sql = format!("SELECT {USER} FROM users WHERE id = CAST(?1 AS BIGINT) OR handle = ?2");
    Ok(tx.prepare_cached(&sql)?.query_row(params![id.map(super::bind::comparison), handle], user_of).optional()?)
}

pub fn remember_rename(tx: &Transaction, bot: i64, by: i64, old: &str, proof: [u8; 32]) -> Result<()> {
    let sql = "INSERT INTO bot_renames (bot_id, by_id, selector, proof) VALUES (?1, ?2, ?3, ?4)";
    tx.execute(sql, params![bot, by, secrets::hash(old), proof])?;
    Ok(())
}

pub fn bot_rename(tx: &Transaction, by: i64, old: &str) -> Result<Option<(i64, [u8; 32])>> {
    let sql = "SELECT bot_id, proof FROM bot_renames WHERE by_id = ?1 AND selector = ?2";
    Ok(tx.query_row(sql, params![by, secrets::hash(old)], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// Whether this is the bot that the messages of an incoming webhook are from.
pub fn is_bot_of_webhook(tx: &Transaction, user_id: i64) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM webhooks WHERE user_id = ?1")?.exists([user_id])?)
}

/// A user, as they see themselves.
pub fn me(tx: &Transaction, user_id: i64) -> Result<Me> {
    let sql = format!("SELECT {USER}, notify FROM users WHERE id = ?1");
    Ok(tx
        .prepare_cached(&sql)?
        .query_row([user_id], |r| Ok(Me { user: user_of(r)?, notify: notify_of(&r.text(11)?) }))?)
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
pub fn people(tx: &Transaction) -> Result<Vec<(Uid, i64, bool)>> {
    let sql = "SELECT account, id, deactivated_at IS NULL FROM users WHERE account IS NOT NULL ORDER BY id";
    let mut all = tx.prepare_cached(sql)?;
    Ok(all.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<QueryResult<_>>()?)
}

/// Who has to get another handle, so that each person has that of their account, and nobody has the one of somebody who is
/// `coming`: contract.md, section 2, "Accounts and users". A bot, and somebody whose account is not there, gives way.
pub fn handle_changes(tx: &Transaction, accounts: &Handles, coming: Option<&str>) -> Result<Vec<(i64, String)>> {
    let mut all = tx.prepare_cached("SELECT id, account, handle FROM users ORDER BY id")?;
    let all = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let all = all.collect::<QueryResult<Vec<(i64, Option<Uid>, String)>>>()?;
    let theirs = |account: &Option<Uid>| account.and_then(|uid| accounts.of.get(&uid));

    let people = all.iter().filter_map(|(_, account, _)| theirs(account));
    let people: HashSet<&str> = people.map(String::as_str).chain(coming).collect();
    // Every handle that is not free: those of before too, so that nobody gets the old one of somebody else.
    let here = all.iter().map(|(_, _, handle)| handle);
    let mut taken: HashSet<String> = accounts.of.values().chain(&accounts.kept).chain(here).cloned().collect();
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
    // No handle starts with '#'.
    let mut out_of_the_way = tx.prepare_cached("UPDATE users SET handle = '#' || CAST(id AS TEXT) WHERE id = ?1")?;
    for (id, _) in changes {
        out_of_the_way.execute([id])?;
    }
    let mut set = tx.prepare_cached("UPDATE users SET handle = ?2 WHERE id = ?1")?;
    for (id, handle) in changes {
        set.execute(params![id, handle])?;
        forget_rename(tx, *id, handle)?;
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
    let sql = "SELECT 1 FROM users WHERE handle = ?1 AND id IS DISTINCT FROM CAST(?2 AS BIGINT)";
    Ok(tx.prepare_cached(sql)?.exists(params![handle, but])?)
}

/// Whose user this is. A bot has no account.
pub fn uid_of(tx: &Transaction, user_id: i64) -> Result<Option<Uid>> {
    Ok(tx.prepare_cached("SELECT account FROM users WHERE id = ?1")?.query_row([user_id], |r| r.get(0))?)
}

/// From here on this workspace does not exist for them, and nothing of it reaches their devices.
pub fn deactivate(tx: &Transaction, user_id: i64, now: Time) -> Result<()> {
    super::push::remove_subscriptions_of(tx, user_id)?;
    tx.execute("DELETE FROM bot_renames WHERE bot_id = ?1 OR by_id = ?1", [user_id])?;
    tx.execute("UPDATE users SET deactivated_at = ?2 WHERE id = ?1", params![user_id, now.0])?;
    Ok(())
}

/// They are in it again, as a member, whatever they were: a role is given with `user.set_role`.
pub fn reactivate(tx: &Transaction, user_id: i64) -> Result<()> {
    tx.execute("UPDATE users SET deactivated_at = NULL, role = 'member' WHERE id = ?1", [user_id])?;
    Ok(())
}

pub fn set_role(tx: &Transaction, user_id: i64, role: Role) -> Result<()> {
    if role == Role::Member {
        tx.execute("DELETE FROM bot_renames WHERE by_id = ?1", [user_id])?;
    }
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

/// The id and the role that an account has here. `None`: it is not in this workspace, or not any more.
pub fn user_of_account(tx: &Transaction, uid: &Uid) -> Result<Option<(i64, Role)>> {
    let sql = "SELECT id, role FROM users WHERE account = ?1 AND deactivated_at IS NULL";
    let user = |r: &Row| Ok((r.get(0)?, role_of(&r.text(1)?)));
    Ok(tx.prepare_cached(sql)?.query_row([uid], user).optional()?)
}

/// The id that an account has or had here, and whether it is in this workspace now.
pub fn known_here(tx: &Transaction, uid: &Uid) -> Result<Option<(i64, bool)>> {
    let sql = "SELECT id, deactivated_at IS NULL FROM users WHERE account = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([uid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// Whether a bot here has this handle, a deactivated one too. Somebody who asks for it does not get it.
pub fn is_handle_of_bot(tx: &Transaction, handle: &str) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM users WHERE handle = ?1 AND kind = 'bot'")?.exists([handle])?)
}

/// Everybody who has an account and is in this workspace, for the page of the demo that asks who to be.
pub fn demo_people(tx: &Transaction) -> Result<Vec<DemoPerson>> {
    let sql = "SELECT id, handle, name, role FROM users
               WHERE account IS NOT NULL AND deactivated_at IS NULL ORDER BY id";
    let mut all = tx.prepare_cached(sql)?;
    let person = |r: &Row| {
        let role = role_of(&r.text(3)?);
        Ok(DemoPerson { id: r.get(0)?, handle: r.get(1)?, name: r.get(2)?, role })
    };
    Ok(all.query_map([], person)?.collect::<QueryResult<_>>()?)
}

fn role_text(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

pub(super) fn role_of(text: &str) -> Role {
    match text {
        "owner" => Role::Owner,
        "admin" => Role::Admin,
        _ => Role::Member,
    }
}
