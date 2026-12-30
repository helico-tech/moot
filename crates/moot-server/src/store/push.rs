//! Where the browsers of the people in a workspace get their pushes, and the key that signs those.

use moot_api::{ApiError, ErrorCode, Time};

use super::{OptionalExtension, QueryResult, Result, Row, Transaction, bind::params, channels::NOTIFIED};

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

#[cfg(not(target_arch = "wasm32"))]
impl Subscription {
    /// Visit each browser with pushes on, until the caller has seen enough.
    pub(crate) fn active(tx: &Transaction, mut visit: impl FnMut(&str) -> bool) -> Result<()> {
        let mut all = tx.prepare_cached("SELECT endpoint FROM push_subscriptions WHERE NOT off")?;
        let rows = all.query_map([], |row| Ok(visit(row.get_ref(0)?.as_str()?)))?;
        for more in rows {
            if !more? {
                break;
            }
        }
        Ok(())
    }

    /// `None` for a service that has no browser here. Stop as soon as one did not fail.
    pub(crate) fn all_failed(tx: &Transaction, failed: impl Fn(&str) -> Option<bool>) -> Result<Option<bool>> {
        let mut found = None;
        Self::active(tx, |endpoint| {
            if let Some(one) = failed(endpoint) {
                found = Some(one);
            }
            found != Some(false)
        })?;
        Ok(found)
    }
}

/// Only what the lock screen uses. The full message includes the entire audience, twice for @channel.
pub(crate) struct PushMessage {
    pub author: String,
    pub channel: Option<String>,
    pub channel_id: i64,
    pub thread_id: Option<i64>,
    pub text: String,
    pub files: Vec<String>,
}

/// Recheck just this recipient with the same predicate as the initial selection.
pub(crate) fn push_message(tx: &Transaction, id: i64, user: i64) -> Result<Option<PushMessage>> {
    let sql = format!(
        "SELECT author.name, c.name, c.id, msg.thread_id, msg.text FROM messages msg
        JOIN users author ON author.id = msg.user_id JOIN channels c ON c.id = msg.channel_id
        WHERE msg.id = ?1 AND msg.deleted_at IS NULL AND EXISTS ({NOTIFIED} AND u.id = ?2)"
    );
    let mut message = tx
        .prepare_cached(&sql)?
        .query_row([id, user], |r| {
            Ok(PushMessage {
                author: r.get(0)?,
                channel: r.get(1)?,
                channel_id: r.get(2)?,
                thread_id: r.get(3)?,
                text: r.get(4)?,
                files: Vec::new(),
            })
        })
        .optional()?;
    if let Some(message) = &mut message
        && message.text.is_empty()
    {
        let sql = "SELECT name FROM files WHERE message_id = ?1 ORDER BY position";
        message.files = tx.prepare_cached(sql)?.query_map([id], |r| r.get(0))?.collect::<QueryResult<_>>()?;
    }
    Ok(message)
}

/// The private key of the workspace. `None`: it is made at the next start.
pub fn push_key(tx: &Transaction) -> Result<Option<Vec<u8>>> {
    Ok(tx.query_row("SELECT push_key FROM workspace", [], |r| r.get(0))?)
}

pub fn set_push_key(tx: &Transaction, key: &[u8]) -> Result<()> {
    tx.execute("UPDATE workspace SET push_key = ?1", [key])?;
    Ok(())
}

pub fn pushes_off() -> ApiError {
    ApiError::new(ErrorCode::Gone, "Notifications were turned off on all your devices.")
}

/// One that is known already goes to whoever has it now. When somebody has too many, the oldest go.
/// Gives how many of their active subscriptions ended for that.
pub fn add_subscription(tx: &Transaction, new: &Subscription, now: Time) -> Result<usize> {
    let Subscription { user_id, session_id, endpoint, p256dh, auth } = new;
    // A page says it again at each load, and does not know what was pressed elsewhere. What a browser subscribes to anew has another `auth`.
    let off = "SELECT EXISTS (SELECT 1 FROM push_subscriptions
                              WHERE user_id = ?1 AND endpoint = ?2 AND auth = ?3 AND off)";
    if tx.query_row(off, params![user_id, endpoint, auth], |r| r.get(0))? {
        return Err(pushes_off().into());
    }
    // Not an update: its new id makes it the newest.
    tx.execute("DELETE FROM push_subscriptions WHERE endpoint = ?1", [endpoint])?;
    tx.execute(
        "INSERT INTO push_subscriptions (user_id, session_id, endpoint, p256dh, auth, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![user_id, session_id, endpoint, p256dh, auth, now.0],
    )?;
    let mut end = tx.prepare_cached(
        "DELETE FROM push_subscriptions WHERE user_id = ?1 AND id NOT IN (
           SELECT id FROM push_subscriptions WHERE user_id = ?1 ORDER BY id DESC LIMIT ?2) RETURNING off",
    )?;
    let mut rows = end.query(params![user_id, MOST])?;
    let mut ended = 0;
    while let Some(row) = rows.next()? {
        ended += usize::from(!row.get::<_, bool>(0)?);
    }
    Ok(ended)
}

/// Only one of their own.
pub fn remove_subscription(tx: &Transaction, user_id: i64, endpoint: &str) -> Result<()> {
    let sql = "DELETE FROM push_subscriptions WHERE user_id = ?1 AND endpoint = ?2";
    tx.execute(sql, params![user_id, endpoint])?;
    Ok(())
}

/// Only while it is still of the same session: whoever signed in again since has a new one with the same endpoint.
pub fn end_subscription(tx: &Transaction, old: &Subscription) -> Result<bool> {
    let sql = "DELETE FROM push_subscriptions WHERE endpoint = ?1 AND session_id = ?2 RETURNING off";
    let off = tx.query_row(sql, params![old.endpoint, old.session_id], |row| row.get::<_, bool>(0)).optional()?;
    Ok(off == Some(false))
}

/// Every one of this person.
pub fn remove_subscriptions_of(tx: &Transaction, user_id: i64) -> Result<()> {
    tx.execute("DELETE FROM push_subscriptions WHERE user_id = ?1", [user_id])?;
    Ok(())
}

/// Every one of this person, by their own wish. They stay, so that `add_subscription` knows them.
pub fn turn_pushes_off(tx: &Transaction, user_id: i64) -> Result<()> {
    tx.execute("UPDATE push_subscriptions SET off = TRUE WHERE user_id = ?1", [user_id])?;
    Ok(())
}

pub fn subscriptions_of(tx: &Transaction, user_id: i64) -> Result<Vec<Subscription>> {
    let sql = "SELECT user_id, session_id, endpoint, p256dh, auth FROM push_subscriptions
         WHERE user_id = ?1 AND NOT off ORDER BY id";
    let one = |r: &Row| {
        Ok(Subscription {
            user_id: r.get(0)?,
            session_id: r.get(1)?,
            endpoint: r.get(2)?,
            p256dh: r.get(3)?,
            auth: r.get(4)?,
        })
    };
    Ok(tx.prepare_cached(sql)?.query_map([user_id], one)?.collect::<QueryResult<_>>()?)
}

/// The sessions that have one.
pub fn subscribed_sessions(tx: &Transaction) -> Result<Vec<i64>> {
    let mut all = tx.prepare_cached("SELECT DISTINCT session_id FROM push_subscriptions")?;
    Ok(all.query_map([], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// The user of each browser that no longer gets pushes.
pub fn end_subscriptions(tx: &Transaction, sessions: &[i64]) -> Result<Vec<i64>> {
    let mut end = tx.prepare_cached("DELETE FROM push_subscriptions WHERE session_id = ?1 RETURNING user_id, off")?;
    let mut ended = Vec::new();
    for session in sessions {
        let mut rows = end.query([session])?;
        while let Some(row) = rows.next()? {
            if !row.get::<_, bool>(1)? {
                ended.push(row.get(0)?);
            }
        }
    }
    Ok(ended)
}

/// The private Worker check must not buffer an entire subscription table or report a partial count.
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
pub fn checked_browsers(tx: &Transaction) -> Result<Vec<String>> {
    let mut statement =
        tx.prepare_cached("SELECT CASE WHEN NOT off THEN endpoint END FROM push_subscriptions LIMIT 1001")?;
    let browsers = statement.query_map([], |row| row.get::<_, Option<String>>(0))?.collect::<QueryResult<Vec<_>>>()?;
    if browsers.len() > 1000 {
        return Err(super::Error::Value);
    }
    Ok(browsers.into_iter().flatten().collect())
}
