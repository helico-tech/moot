//! The Workspace owns the queue. Server remembers only which objects need another visit.
use std::collections::BTreeSet;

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
use crate::secrets;

const PAGE: usize = 32;
const DIAGNOSTIC_ROWS: usize = 256;

/// A fixed-size receipt. Never send a list of active users or their endpoints back to Server.
#[derive(Default, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    pub dropped: usize,
    pub no_subscription: u64,
    pub looking: [u64; SERVICES.len()],
    pub too_many: usize,
}

fn service(endpoint: &str) -> Option<usize> {
    let name = push_protocol::service_of(endpoint)?;
    SERVICES.iter().position(|s| s.trim_start_matches('.') == name)
}

/// The extra query must not scan the channel again. Seek by active user, including
/// off rows in the limit. Omit the observation rather than report a partial count.
fn looking_counts(tx: &Transaction, message: i64, looking: &str) -> Result<[u64; SERVICES.len()]> {
    let sql = format!(
        "SELECT id, CASE WHEN NOT off AND EXISTS ({NOTIFIED} AND u.id = b.user_id) THEN endpoint END
         FROM push_subscriptions b INDEXED BY push_user
         WHERE b.user_id IN (SELECT value FROM json_each(?2)) LIMIT ?3"
    );
    let mut statement = tx.prepare_cached(&sql)?;
    let mut rows = statement.query(params![message, looking, (DIAGNOSTIC_ROWS + 1) as i64])?;
    let mut counts = [0; SERVICES.len()];
    for _ in 0..DIAGNOSTIC_ROWS {
        let Some(row) = rows.next()? else { return Ok(counts) };
        if let Some(i) = row.optional_text(1)?.as_deref().and_then(service) {
            counts[i] += 1;
        }
    }
    if rows.next()?.is_some() {
        return Err(Error::Value);
    }
    Ok(counts)
}

/// In the message transaction, after mentions, only on the new-message branch. Nobody active
/// at that point can become eligible by going away while the queue drains.
pub fn enqueue(tx: &Transaction, key: &Key, message: i64, looking: &[i64]) -> Result<Notes> {
    lifecycle::gate(tx, key, false)?;
    let observe = !looking.is_empty() && looking.len() <= DIAGNOSTIC_ROWS;
    let looking = serde_json::to_string(looking)?;
    // Count people without subscriptions during the mandatory audience count, not in another scan.
    let sql = format!(
        "SELECT count(b.id) FILTER (WHERE p.user_id NOT IN (SELECT value FROM json_each(?2))),
                             count(*) FILTER (WHERE p.id IS NULL)
        FROM ({NOTIFIED}) n LEFT JOIN push_subscriptions p INDEXED BY push_user ON p.user_id = n.id AND NOT p.off
        LEFT JOIN push_browsers b ON b.subscription_id = p.id"
    );
    let (count, none): (usize, u32) = tx.query_row(&sql, params![message, looking], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut notes = Notes { no_subscription: none.into(), ..Default::default() };
    if observe {
        notes.looking = looking_counts(tx, message, &looking).unwrap_or_default();
    }
    if count == 0 {
        return Ok(notes);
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
        SELECT ?1, browser FROM (SELECT p.user_id, p.id, b.id AS browser
          FROM ({NOTIFIED}) n JOIN push_subscriptions p ON p.user_id = n.id
          JOIN push_browsers b ON b.subscription_id = p.id
          WHERE NOT p.off AND p.user_id NOT IN (SELECT value FROM json_each(?2))
          ORDER BY p.user_id DESC, p.id DESC LIMIT ?3) ORDER BY user_id, id"
    );
    tx.execute(&sql, params![message, looking, WAITING as i64])?;
    notes.dropped = dropped;
    Ok(notes)
}

/// A short-lived offer, not an authorization. No endpoint, message or browser key leaves with it.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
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
    let service = service(&row.text(5)?);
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
pub fn gone(tx: &Transaction, key: &Key, browser: i64) -> Result<bool> {
    lifecycle::gate(tx, key, false)?;
    Ok(tx.execute(
        "DELETE FROM push_subscriptions WHERE id = (SELECT subscription_id FROM push_browsers WHERE id = ?1)",
        [browser],
    )? == 1)
}

pub enum Taken {
    Post(Box<News>, [u8; 32]),
    Skipped(&'static str),
}

/// Commit consumption before releasing a post. Interruption after this point can lose it,
/// but neither a repeated alarm nor a lost RPC reply can send a second copy.
pub fn take(tx: &Transaction, key: &Key, offer: &Target, signed_in: bool, looking: bool) -> Result<Option<Taken>> {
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
        return Ok(Some(Taken::Skipped("signed_out")));
    }
    if looking {
        return Ok(Some(Taken::Skipped("looking")));
    }
    Ok(Some(match push_protocol::news(tx, message, browser)? {
        Some(news) => Taken::Post(Box::new(news), secrets::hash(&subscription.endpoint)),
        None => Taken::Skipped("deleted"),
    }))
}

/// A zero skips this service. Otherwise stop as soon as enough distinct browsers
/// disprove “all failed”. Never send one workspace the hashes from another.
pub type Needed = [usize; SERVICES.len()];
pub type Browsers = [BTreeSet<[u8; 32]>; SERVICES.len()];

pub fn browsers(tx: &Transaction, key: &Key, needed: Needed) -> Result<Browsers> {
    lifecycle::gate(tx, key, false)?;
    let mut seen = Browsers::default();
    if needed.iter().any(|&n| n > 3) {
        return Err(Error::Value);
    }
    scan_browsers(tx, |i, endpoint| {
        if seen[i].len() < needed[i] {
            seen[i].insert(secrets::hash(endpoint));
        }
        seen.iter().zip(needed).all(|(ids, limit)| ids.len() >= limit)
    })?;
    Ok(seen)
}

pub type Down = [bool; SERVICES.len()];

/// The admin poll needs only one match. An incomplete scan cannot give an all-clear.
pub fn affected(tx: &Transaction, down: Down) -> Result<bool> {
    if !down.contains(&true) {
        return Ok(false);
    }
    scan_browsers(tx, |i, _| down[i])
}

fn scan_browsers(tx: &Transaction, mut stop: impl FnMut(usize, &str) -> bool) -> Result<bool> {
    // Off subscriptions count towards the read budget too. Read one extra id to
    // distinguish an exact fit from a partial census, which proves nothing.
    let mut statement = tx.prepare_cached(
        "SELECT id, CASE WHEN NOT off THEN endpoint END FROM push_subscriptions WHERE id > ?1 ORDER BY id LIMIT ?2",
    )?;
    let mut after = 0i64;
    for page in 0..=DIAGNOSTIC_ROWS / PAGE {
        let sentinel = page * PAGE == DIAGNOSTIC_ROWS;
        let mut rows = statement.query([after, if sentinel { 1 } else { PAGE as i64 }])?;
        for _ in 0..PAGE {
            let Some(row) = rows.next()? else { return Ok(false) };
            if sentinel {
                return Err(Error::Value);
            }
            after = row.get(0)?;
            let Some(endpoint) = row.optional_text(1)? else { continue };
            if let Some(i) = service(&endpoint)
                && stop(i, &endpoint)
            {
                return Ok(true);
            }
        }
    }
    Err(Error::Value)
}

// Server database below. Only the serialized Server turn moves a wake or admits a batch.

// A positive push_after skips a prefix that had no free places; zero starts at the head.
// A release may invalidate that scan or wake a blocked queue, never shorten a failed RPC's rest.
const RECOVERING: i64 = -1;
const BLOCKED: i64 = -2;

/// Persist this before calling Workspace, with the recovery alarm already armed.
pub fn mark(tx: &Transaction, address: &str, now: Time) -> Result<Key> {
    let key = lifecycle::route(tx, address)?.ok_or(Error::Value)?;
    let sql = "UPDATE workspaces SET push_due = min(coalesce(push_due, ?2), ?2) WHERE id = ?1 AND push_after <> ?3";
    tx.execute(sql, [key.id, now.0, RECOVERING])?;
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
    let key = lifecycle::by_id(tx, id)?.key;
    recover(tx, &key, now)?;
    Ok(Some((key, i64::max(after, 0))))
}

/// An interrupted page or Take can leave an intent in Workspace. Check again in one minute,
/// even if another browser finishes or a new message arrives before then.
pub fn recover(tx: &Transaction, key: &Key, now: Time) -> Result<()> {
    let sql = "UPDATE workspaces SET push_due = ?1, push_after = ?2
               WHERE id = ?3 AND incarnation = ?4 AND generation = ?5";
    tx.execute(sql, params![now.0 + 60_000, RECOVERING, key.id, key.stamp, key.generation])?;
    Ok(())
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

#[derive(Serialize)]
pub struct Selection {
    batch: Vec<Attempt>,
    /// Indices into this turn's running sends. Only their completion can reopen the skipped page.
    blockers: Vec<usize>,
}

pub fn select(
    tx: &Transaction,
    key: &Key,
    after: i64,
    page: Vec<Target>,
    running: &[Attempt],
    now: Time,
) -> Result<Selection> {
    active(tx, key)?;
    let mut places = Places::default();
    for attempt in running {
        if !places.take(attempt.target.whose(attempt.key.id)) {
            return Err(Error::Value);
        }
    }
    let empty = page.is_empty() && after == 0;
    let tail = page.last().filter(|_| page.len() == PAGE).map(|t| t.id);
    let mut batch = Vec::new();
    for target in &page {
        if !running.iter().any(|a| a.key == *key && a.target.id == target.id) && places.take(target.whose(key.id)) {
            batch.push(Attempt { key: key.clone(), target: target.clone() });
        }
    }
    // Restart a partially admitted page, but keep the earlier, still-saturated prefix.
    // When all places are occupied, any completion can make the unseen tail worth a visit.
    let mut blockers = Vec::new();
    let (next, due) = if empty {
        (0, None)
    } else if !batch.is_empty() {
        (after, Some(now.0 + 100))
    } else {
        for (index, attempt) in running.iter().enumerate() {
            let out = attempt.target.whose(attempt.key.id);
            if places.full()
                || page.iter().any(|target| {
                    (attempt.key == *key && attempt.target.id == target.id) || places.blocks(out, target.whose(key.id))
                })
            {
                blockers.push(index);
            }
        }
        match tail.filter(|_| !places.full()) {
            Some(last) => (last, Some(now.0 + 100)),
            None => (BLOCKED, Some(now.0 + 10_000)),
        }
    };
    tx.execute("UPDATE workspaces SET push_after = ?2, push_due = ?3 WHERE id = ?1", params![key.id, next, due])?;
    Ok(Selection { batch, blockers })
}

/// The whole set of reservations disappears on eviction. Otherwise only restart the
/// matching generation whose scan depended on the released place. Never shorten recovery.
pub fn released(tx: &Transaction, resume: Option<(Key, i64)>, now: Time) -> Result<()> {
    let (key, after) = resume.as_ref().map_or((None, 0), |(key, after)| (Some(key), *after));
    let sql = "UPDATE workspaces SET push_due = min(push_due, ?1), push_after = ?6
               WHERE deleted_at IS NULL AND (push_after = ?2 OR push_after > 0)
               AND (?3 IS NULL OR (id = ?3 AND incarnation = ?4 AND generation = ?5))";
    tx.execute(
        sql,
        params![now.0 + 100, BLOCKED, key.map(|k| k.id), key.map(|k| &k.stamp), key.map(|k| k.generation), after],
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
