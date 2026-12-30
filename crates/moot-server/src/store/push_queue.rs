//! The Workspace owns the queue. Server remembers only which objects need another visit.
use moot_api::Time;
use serde::{Deserialize, Serialize};

use super::{
    self as store, Error, OptionalExtension, QueryResult, Result, Row, Subscription, Transaction, Uid,
    bind::params,
    channels::NOTIFIED,
    lifecycle::{self, Key},
};
use crate::push_protocol::{self, News, SERVICES};
use crate::push_turns::{Places, WAITING, Whose};

const PAGE: usize = 32;

/// In the message transaction, after mentions, only on the new-message branch. Nobody active
/// at that point can become eligible by going away while the queue drains.
pub fn enqueue(tx: &Transaction, key: &Key, message: i64, looking: &[i64]) -> Result<usize> {
    lifecycle::gate(tx, key, false)?;
    let looking = serde_json::to_string(looking)?;
    let from = format!(
        "FROM ({NOTIFIED}) n JOIN push_subscriptions p ON p.user_id = n.id
                        JOIN push_browsers b ON b.subscription_id = p.id
                        WHERE NOT p.off AND p.user_id NOT IN (SELECT value FROM json_each(?2))"
    );
    let count: usize = tx.query_row(&format!("SELECT count(*) {from}"), params![message, looking], |r| r.get(0))?;
    if count == 0 {
        return Ok(0);
    }
    let waiting: usize = tx.query_row("SELECT count(*) FROM push_queue", [], |r| r.get(0))?;
    let dropped = (waiting + count).saturating_sub(WAITING);
    if dropped > 0 {
        tx.execute(
            "DELETE FROM push_queue WHERE id IN (SELECT id FROM push_queue ORDER BY id LIMIT ?1)",
            [dropped.min(waiting) as i64],
        )?;
    }
    // As on native, keep the newest tail even when one message has more than WAITING browsers.
    let sql = format!(
        "INSERT INTO push_queue(message_id, browser)
        SELECT ?1, browser FROM (SELECT p.user_id, p.id, b.id AS browser {from}
          ORDER BY p.user_id DESC, p.id DESC LIMIT ?3) ORDER BY user_id, id"
    );
    tx.execute(&sql, params![message, looking, WAITING as i64])?;
    Ok(dropped)
}

/// A short-lived offer, not an authorization. No endpoint, message or browser key leaves with it.
#[derive(Serialize, Deserialize, PartialEq)]
pub struct Target {
    id: i64,
    pub browser: i64,
    pub user: i64,
    session: i64,
    uid: Option<Uid>,
    service: Option<usize>,
}

const TARGET: &str = "SELECT q.id, b.id, p.user_id, p.session_id, u.account, p.endpoint";
const BROWSERS: &str = "FROM push_queue q JOIN push_browsers b ON b.id = q.browser
    JOIN push_subscriptions p ON p.id = b.subscription_id JOIN users u ON u.id = p.user_id";

fn target(row: &Row) -> QueryResult<Target> {
    let name = push_protocol::service_of(&row.text(5)?);
    let service = SERVICES.iter().position(|s| Some(s.trim_start_matches('.')) == name);
    Ok(Target {
        id: row.get(0)?,
        browser: row.get(1)?,
        user: row.get(2)?,
        session: row.get(3)?,
        uid: row.get(4)?,
        service,
    })
}

pub fn page(tx: &Transaction, key: &Key, after: i64) -> Result<Vec<Target>> {
    lifecycle::gate(tx, key, false)?;
    let sql = format!("{TARGET} {BROWSERS} WHERE q.id > ?1 ORDER BY q.id LIMIT ?2");
    Ok(tx.prepare_cached(&sql)?.query_map([after, PAGE as i64], target)?.collect::<QueryResult<_>>()?)
}

/// A late 404 or 410 may only end this exact revision, in this generation.
pub fn gone(tx: &Transaction, key: &Key, browser: i64) -> Result<()> {
    lifecycle::gate(tx, key, false)?;
    tx.execute(
        "DELETE FROM push_subscriptions WHERE id = (SELECT subscription_id FROM push_browsers WHERE id = ?1)",
        [browser],
    )?;
    Ok(())
}

/// Commit consumption before releasing a post. Interruption after this point can lose it,
/// but neither a repeated alarm nor a lost RPC reply can send a second copy.
pub fn take(tx: &Transaction, key: &Key, offer: &Target, signed_in: bool, looking: bool) -> Result<Option<News>> {
    lifecycle::gate(tx, key, false)?;
    let sql = format!("{TARGET}, q.message_id, p.p256dh, p.auth {BROWSERS} WHERE q.id = ?1");
    let current = tx
        .query_row(&sql, [offer.id], |r| {
            let subscription = Subscription {
                user_id: r.get(2)?,
                session_id: r.get(3)?,
                endpoint: r.get(5)?,
                p256dh: r.get(7)?,
                auth: r.get(8)?,
            };
            Ok((target(r)?, r.get(6)?, subscription))
        })
        .optional()?;
    let Some((current, message, subscription)) = current else { return Ok(None) };
    if &current != offer {
        return Ok(None);
    }
    tx.execute("DELETE FROM push_queue WHERE id = ?1", [offer.id])?;
    let Ok(browser) = push_protocol::check(&subscription) else {
        gone(tx, key, offer.browser)?;
        return Ok(None);
    };
    if !signed_in {
        gone(tx, key, offer.browser)?;
        return Ok(None);
    }
    if looking {
        return Ok(None);
    }
    push_protocol::news(tx, message, browser)
}

// Server database below. Only the serialized Server turn moves a wake or admits a batch.

/// Persist this before calling Workspace, with the recovery alarm already armed.
pub fn mark(tx: &Transaction, address: &str, now: Time) -> Result<Key> {
    let key = lifecycle::route(tx, address)?.ok_or(Error::Value)?;
    tx.execute("UPDATE workspaces SET push_due = min(coalesce(push_due, ?2), ?2) WHERE id = ?1", [key.id, now.0])?;
    Ok(key)
}

fn active(tx: &Transaction, key: &Key) -> Result<()> {
    if lifecycle::route(tx, &key.address)?.as_ref() != Some(key) {
        return Err(Error::WrongSchema);
    }
    Ok(())
}

pub fn wake(tx: &Transaction) -> Result<Option<i64>> {
    Ok(tx.query_row(
        "SELECT min(push_due) FROM workspaces WHERE ready AND deleted_at IS NULL AND NOT opening AND NOT purging",
        [],
        |r| r.get(0),
    )?)
}

/// One object per alarm, oldest deadline first. If it fails, other objects get their turns.
pub fn visit(tx: &Transaction, now: Time) -> Result<Option<(Key, i64)>> {
    let sql = "SELECT id, push_after FROM workspaces WHERE ready AND deleted_at IS NULL AND NOT opening AND NOT purging
               AND push_due <= ?1 ORDER BY push_due, id LIMIT 1";
    let next = tx.query_row(sql, [now.0], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((id, after)) = next else { return Ok(None) };
    tx.execute("UPDATE workspaces SET push_due = ?2 WHERE id = ?1", [id, now.0 + 60_000])?;
    Ok(Some((lifecycle::by_id(tx, id)?.key, after)))
}

#[derive(Serialize, Deserialize)]
pub struct Attempt {
    pub key: Key,
    pub target: Target,
}

impl Target {
    fn whose(&self, workspace: i64) -> Whose {
        let service = self.service.and_then(|i| SERVICES.get(i)).copied().unwrap_or_default();
        Whose { service, workspace, user: self.user }
    }
}

pub fn select(
    tx: &Transaction,
    key: &Key,
    after: i64,
    page: Vec<Target>,
    running: &[Attempt],
    now: Time,
) -> Result<Vec<Attempt>> {
    active(tx, key)?;
    let mut places = Places::default();
    for attempt in running {
        if !places.take(attempt.target.whose(attempt.key.id)) {
            return Err(Error::Value);
        }
    }
    let empty = page.is_empty() && after == 0;
    let next = page.last().filter(|_| page.len() == PAGE).map_or(0, |t| t.id);
    let mut batch = Vec::new();
    for target in page {
        if !running.iter().any(|a| a.key == *key && a.target.id == target.id) && places.take(target.whose(key.id)) {
            batch.push(Attempt { key: key.clone(), target });
        }
    }
    // Scan beyond a saturated person. After the last page, a completion wakes blocked work sooner.
    let blocked = batch.is_empty() && next == 0 && !running.is_empty();
    let due = (!empty).then_some(now.0 + if blocked { 10_000 } else { 100 });
    tx.execute("UPDATE workspaces SET push_after = ?2, push_due = ?3 WHERE id = ?1", params![key.id, next, due])?;
    Ok(batch)
}

pub fn released(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute(
        "UPDATE workspaces SET push_due = ?1 WHERE push_due > ?1 AND push_due <= ?2",
        [now.0 + 100, now.0 + 10_000],
    )?;
    Ok(())
}

/// Session numbers alone do not prove that the subscription belongs to this user.
pub fn session(tx: &Transaction, attempt: &Attempt, now: Time) -> Result<Option<u32>> {
    active(tx, &attempt.key)?;
    let Target { uid, session, .. } = &attempt.target;
    let sql = "SELECT 1 FROM sessions s JOIN accounts a ON a.id = s.account_id WHERE s.id = ?1 AND a.uid = ?2";
    if !tx.prepare_cached(sql)?.exists(params![session, uid])? {
        return Ok(None);
    }
    store::workspaces_of_session(tx, *session, now)
}
