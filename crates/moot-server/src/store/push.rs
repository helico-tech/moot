//! Where the browsers of the people in a workspace get their pushes, and the key that signs those.

use moot_api::{ApiError, ErrorCode, Time};
use rusqlite::{Row, Transaction, params};

use super::Result;

/// How many one person has.
const MOST: u32 = 20;

/// One browser, as it said it itself: contract.md, section 4, "push".
#[derive(Debug, Clone, PartialEq)]
pub struct Subscription {
    pub user_id: i64,
    /// In the server's database. When it has ended, nothing goes there any more.
    pub session_id: i64,
    /// Whoever knows it can send there: it is in no log.
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// The private key of the workspace. `None`: it is made at the next start.
pub fn push_key(tx: &Transaction) -> Result<Option<Vec<u8>>> {
    Ok(tx.query_row("SELECT push_key FROM workspace", [], |r| r.get(0))?)
}

pub fn set_push_key(tx: &Transaction, key: &[u8]) -> Result<()> {
    tx.execute("UPDATE workspace SET push_key = ?1", [key])?;
    Ok(())
}

/// One that is known already goes to whoever has it now. When somebody has too many, the oldest go.
pub fn add_subscription(tx: &Transaction, new: &Subscription, now: Time) -> Result<()> {
    let Subscription { user_id, session_id, endpoint, p256dh, auth } = new;
    // A page says it again at each load, and does not know what was pressed elsewhere. What a browser subscribes to anew has another `auth`.
    let off = "SELECT EXISTS (SELECT 1 FROM push_subscriptions WHERE user_id = ?1 AND endpoint = ?2 AND auth = ?3 AND off = 1)";
    if tx.query_row(off, params![user_id, endpoint, auth], |r| r.get(0))? {
        let text = "Notifications were turned off on all your devices.";
        return Err(ApiError::new(ErrorCode::Gone, text).into());
    }
    // Not an update: its new id makes it the newest.
    tx.execute("DELETE FROM push_subscriptions WHERE endpoint = ?1", [endpoint])?;
    tx.execute(
        "INSERT INTO push_subscriptions (user_id, session_id, endpoint, p256dh, auth, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![user_id, session_id, endpoint, p256dh, auth, now.0],
    )?;
    tx.execute(
        "DELETE FROM push_subscriptions WHERE user_id = ?1 AND id NOT IN (
           SELECT id FROM push_subscriptions WHERE user_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![user_id, MOST],
    )?;
    Ok(())
}

/// Only one of their own.
pub fn remove_subscription(tx: &Transaction, user_id: i64, endpoint: &str) -> Result<()> {
    let sql = "DELETE FROM push_subscriptions WHERE user_id = ?1 AND endpoint = ?2";
    tx.execute(sql, params![user_id, endpoint])?;
    Ok(())
}

/// Only while it is still of the same session: whoever signed in again since has a new one with the same endpoint.
pub fn end_subscription(tx: &Transaction, old: &Subscription) -> Result<()> {
    let sql = "DELETE FROM push_subscriptions WHERE endpoint = ?1 AND session_id = ?2";
    tx.execute(sql, params![old.endpoint, old.session_id])?;
    Ok(())
}

/// Every one of this person.
pub fn remove_subscriptions_of(tx: &Transaction, user_id: i64) -> Result<()> {
    tx.execute("DELETE FROM push_subscriptions WHERE user_id = ?1", [user_id])?;
    Ok(())
}

/// Every one of this person, by their own wish. They stay, so that `add_subscription` knows them.
pub fn turn_pushes_off(tx: &Transaction, user_id: i64) -> Result<()> {
    tx.execute("UPDATE push_subscriptions SET off = 1 WHERE user_id = ?1", [user_id])?;
    Ok(())
}

pub fn subscriptions_of(tx: &Transaction, user_id: i64) -> Result<Vec<Subscription>> {
    let sql = "SELECT user_id, session_id, endpoint, p256dh, auth FROM push_subscriptions
         WHERE user_id = ?1 AND off = 0 ORDER BY id";
    let one = |r: &Row| {
        Ok(Subscription {
            user_id: r.get(0)?,
            session_id: r.get(1)?,
            endpoint: r.get(2)?,
            p256dh: r.get(3)?,
            auth: r.get(4)?,
        })
    };
    Ok(tx.prepare_cached(sql)?.query_map([user_id], one)?.collect::<rusqlite::Result<_>>()?)
}

/// The sessions that have one.
pub fn subscribed_sessions(tx: &Transaction) -> Result<Vec<i64>> {
    let mut all = tx.prepare_cached("SELECT DISTINCT session_id FROM push_subscriptions")?;
    Ok(all.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

pub fn end_subscriptions(tx: &Transaction, sessions: &[i64]) -> Result<()> {
    let mut end = tx.prepare_cached("DELETE FROM push_subscriptions WHERE session_id = ?1")?;
    for session in sessions {
        end.execute([session])?;
    }
    Ok(())
}
