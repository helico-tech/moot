use moot_api::{ApiError, Channel, ErrorCode, Time, User, UserRef, Webhook, WebhookKind, Workspace};
use serde_json::Value;

use super::events::frame_text;
use super::{
    Error, OptionalExtension, QueryResult, Result, Row, Transaction, Uid, bind::params, newest_seq, user, workspace,
};

/// What the two kinds have that the other has not.
pub enum Way<'a> {
    Incoming { channel_id: i64, user_id: i64, hash: &'a [u8; 32] },
    Outgoing { url: &'a str, secret: &'a str },
}

/// An outgoing one starts behind the newest event.
pub fn add_webhook(tx: &Transaction, name: &str, way: Way, created_by: i64, now: Time) -> Result<Webhook> {
    let id: i64 = match way {
        Way::Incoming { channel_id, user_id, hash } => tx.query_row(
            "INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
             VALUES ('incoming', ?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            params![name, channel_id, user_id, hash, created_by, now.0],
            |r| r.get(0),
        )?,
        Way::Outgoing { url, secret } => tx.query_row(
            "INSERT INTO webhooks (kind, name, url, secret, cursor_seq, created_by, created_at)
             VALUES ('outgoing', ?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            params![name, url, secret, newest_seq(tx)?, created_by, now.0],
            |r| r.get(0),
        )?,
    };
    webhook(tx, id)
}

/// What a `Webhook` is made from, in the order `webhook_of` reads it.
const WEBHOOK: &str = "id, kind, name, channel_id, user_id, url, created_by, created_at, arrived_at, failed_at, reason";

fn webhook_of(r: &Row) -> QueryResult<Webhook> {
    Ok(Webhook {
        id: r.get(0)?,
        kind: if r.text(1)? == "incoming" { WebhookKind::Incoming } else { WebhookKind::Outgoing },
        name: r.get(2)?,
        channel_id: r.get(3)?,
        user_id: r.get(4)?,
        // The whole address is often a secret itself.
        host: r.optional_text(5)?.and_then(|url| Some(url::Url::parse(&url).ok()?.host_str()?.into())),
        created_by: r.get(6)?,
        created_at: Time(r.get(7)?),
        arrived_at: r.get::<_, Option<i64>>(8)?.map(Time),
        failed_at: r.get::<_, Option<i64>>(9)?.map(Time),
        reason: r.get(10)?,
        // Only the list needs the queue length and the count in memory. Both are zero when made.
        waiting: 0,
        last_hour: 0,
    })
}

/// All of them, the oldest first.
pub fn webhooks(tx: &Transaction) -> Result<Vec<Webhook>> {
    let sql = format!("SELECT {WEBHOOK} FROM webhooks ORDER BY id");
    Ok(tx.prepare_cached(&sql)?.query_map([], webhook_of)?.collect::<QueryResult<_>>()?)
}

pub fn webhook(tx: &Transaction, id: i64) -> Result<Webhook> {
    let missing = || Error::Api(ApiError::new(ErrorCode::NotFound, "That webhook doesn’t exist."));
    if !super::bind::exact_integer(id) {
        return Err(missing());
    }
    let sql = format!("SELECT {WEBHOOK} FROM webhooks WHERE id = ?1");
    tx.prepare_cached(&sql)?.query_row([id], webhook_of).optional()?.ok_or_else(missing)
}

pub fn remove_webhook(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM webhooks WHERE id = ?1", [id])?;
    Ok(())
}

/// Takes somebody out of every channel. In a direct message the people never change.
pub fn leave_channels(tx: &Transaction, user_id: i64) -> Result<()> {
    let sql = "DELETE FROM members WHERE user_id = ?1 AND channel_id IN (SELECT id FROM channels WHERE kind <> 'dm')";
    tx.execute(sql, [user_id])?;
    Ok(())
}

/// Where something that comes in goes.
#[derive(Debug, Clone, Copy)]
pub struct Hook {
    pub id: i64,
    pub channel_id: i64,
    /// The bot that says it.
    pub user_id: i64,
    /// Whether the bot is in the channel.
    pub is_in: bool,
}

/// The incoming webhook with this token, while its bot is active, and whoever made it an active admin: they know the token.
pub fn webhook_behind(tx: &Transaction, hash: &[u8; 32]) -> Result<Option<Hook>> {
    let sql = "SELECT w.id, w.channel_id, w.user_id,
                 EXISTS (SELECT 1 FROM members m WHERE m.channel_id = w.channel_id AND m.user_id = w.user_id)
               FROM webhooks w JOIN users u ON u.id = w.user_id JOIN users maker ON maker.id = w.created_by
               WHERE w.hash = ?1 AND u.deactivated_at IS NULL AND maker.role <> 'member' AND maker.deactivated_at IS NULL";
    let hook = |r: &Row| Ok(Hook { id: r.get(0)?, channel_id: r.get(1)?, user_id: r.get(2)?, is_in: r.get(3)? });
    Ok(tx.prepare_cached(sql)?.query_row([hash], hook).optional()?)
}

/// The ids of those that get the events.
pub fn outgoing(tx: &Transaction) -> Result<Vec<i64>> {
    let mut all = tx.prepare_cached("SELECT id FROM webhooks WHERE kind = 'outgoing' ORDER BY id")?;
    Ok(all.query_map([], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// What an outgoing webhook has to do now.
#[derive(Debug)]
pub enum Due {
    /// It has been deleted.
    Gone,
    /// Nothing up to this event.
    Nothing { seq: i64 },
    /// Its old place was older than what is stored, or of a later copy of the database.
    Reset { seq: i64, lost: bool },
    /// Whoever made it is no active admin any more.
    Stopped { seq: i64 },
    /// Post this event.
    Send(Box<Delivery>),
}

/// What an outgoing webhook sends, and where.
#[derive(Debug)]
pub struct Delivery {
    pub seq: i64,
    pub at: Time,
    /// As the stream has it.
    pub event: String,
    pub workspace: Workspace,
    /// Whether something before it was not delivered.
    pub missed: bool,
    /// The two of the event, as they are now.
    pub channel: Option<Channel>,
    pub user: Option<User>,
    pub url: String,
    pub secret: String,
    /// The account of whoever made the webhook.
    pub maker: Option<Uid>,
}

/// Which events an outgoing webhook gets: those of a public channel, and those for everyone.
const FOR_WEBHOOKS: &str = "((e.channel_id IS NULL AND e.user_id IS NULL)
     OR EXISTS (SELECT 1 FROM channels WHERE id = e.channel_id AND kind = 'public'))";

/// Lightweight alarm scan. Only selected hooks need to load the payload and signing material.
#[cfg(target_arch = "wasm32")]
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct PendingHook {
    pub id: i64,
    pub cursor: i64,
    pub retry_seq: Option<i64>,
    pub retry_stage: u32,
    pub failed_at: Option<Time>,
    pub creator: i64,
    pub seq: Option<i64>,
    pub reset: bool,
}

#[cfg(target_arch = "wasm32")]
impl PendingHook {
    /// Clean-up may advance across private events without changing the event in flight.
    pub fn same_head(&self, next: &Self) -> bool {
        self == next
            || (!self.reset
                && self.cursor < next.cursor
                && self.seq.is_some()
                && (Self { cursor: next.cursor, ..*self }) == *next)
    }
}

#[cfg(target_arch = "wasm32")]
const HEAD_PAGE: i64 = 128;

#[cfg(target_arch = "wasm32")]
fn check_hook_limit(tx: &Transaction) -> Result<()> {
    if tx.prepare_cached("SELECT 1 FROM webhooks LIMIT 1 OFFSET ?1")?.exists([i64::from(crate::webhooks::MOST)])? {
        return Err(Error::Value);
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn pending_hooks(tx: &Transaction, id: Option<i64>) -> Result<Vec<PendingHook>> {
    let sql = format!(
        "SELECT w.id, w.cursor_seq, w.retry_seq, w.retry_stage, w.failed_at, w.created_by,
          (SELECT min(e.seq) FROM events e WHERE e.seq > w.cursor_seq AND e.seq <= w.cursor_seq + ?2 AND {FOR_WEBHOOKS}),
          w.cursor_seq < (SELECT coalesce(min(seq), 1) - 1 FROM events)
            OR w.cursor_seq > (SELECT coalesce(max(seq), 0) FROM events)
         FROM webhooks w WHERE kind = 'outgoing' AND (?1 IS NULL OR w.id = ?1) ORDER BY w.id"
    );
    let pending = |r: &Row| {
        Ok(PendingHook {
            id: r.get(0)?,
            cursor: r.get(1)?,
            retry_seq: r.get(2)?,
            retry_stage: r.get(3)?,
            failed_at: r.get::<_, Option<i64>>(4)?.map(Time),
            creator: r.get(5)?,
            seq: r.get(6)?,
            reset: r.get(7)?,
        })
    };
    Ok(tx.prepare_cached(&sql)?.query_map(params![id, HEAD_PAGE], pending)?.collect::<QueryResult<_>>()?)
}

/// A restored cursor can appear valid after the very next append. Mark it missed
/// before selecting senders or counting the events about to expire.
#[cfg(target_arch = "wasm32")]
fn rewind_future(tx: &Transaction) -> Result<Vec<i64>> {
    check_hook_limit(tx)?;
    let sql = "UPDATE webhooks SET cursor_seq = (SELECT coalesce(min(seq), 1) - 1 FROM events), missed = TRUE
               WHERE kind = 'outgoing' AND cursor_seq > (SELECT coalesce(max(seq), 0) FROM events) RETURNING id";
    Ok(tx.prepare_cached(sql)?.query_map([], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// One page per hook. Only an alarm can advance through a verified private page.
/// The SQL cursor survives eviction; no scheduling hint can skip a public event.
#[cfg(target_arch = "wasm32")]
pub fn webhook_heads(tx: &Transaction, advance: bool) -> Result<(Vec<PendingHook>, bool)> {
    let rewound = rewind_future(tx)?;
    let mut hooks = pending_hooks(tx, None)?;
    // Resume these on the following turn, just as after a claimed reset.
    hooks.retain(|hook| !rewound.contains(&hook.id));
    let newest = newest_seq(tx)?;
    let mut more = !rewound.is_empty() && newest > 0;
    for hook in &hooks {
        if hook.reset || hook.seq.is_some() || hook.cursor >= newest {
            continue;
        }
        let through = newest.min(hook.cursor.saturating_add(HEAD_PAGE));
        if advance {
            // pending_hooks found no eligible event in this range in this same transaction.
            // Verify contiguity too, and never retire a retry as a side effect of scanning.
            let sql = "UPDATE webhooks SET cursor_seq = ?3 WHERE id = ?1 AND cursor_seq = ?2
                AND (retry_seq IS NULL OR retry_seq > ?3)
                AND (SELECT count(*) FROM events WHERE seq > ?2 AND seq <= ?3) = ?3 - ?2";
            if tx.execute(sql, params![hook.id, hook.cursor, through])? != 1 {
                return Err(Error::Value);
            }
        }
        more |= through < newest;
    }
    Ok((hooks, more))
}

/// Record the delay stage with the failure, never in the disposable alarm hints.
#[cfg(target_arch = "wasm32")]
pub fn webhook_retry(tx: &Transaction, id: i64, seq: i64, at: Time, reason: &'static str) -> Result<()> {
    webhook_failed(tx, id, at, reason)?;
    let sql = "UPDATE webhooks SET retry_seq = ?2,
                 retry_stage = CASE WHEN retry_seq = ?2 THEN min(retry_stage + 1, ?3) ELSE 1 END
               WHERE id = ?1";
    tx.execute(sql, params![id, seq, crate::webhook_protocol::RETRY_SECONDS.len() as i64])?;
    Ok(())
}

/// The next event for this webhook. `seen`: up to where the last look found nothing, so that the next one is short, however long nobody
/// writes in a public channel.
pub fn next_for(tx: &Transaction, id: i64, seen: i64) -> Result<Due> {
    let sql =
        "SELECT w.url, w.secret, w.cursor_seq, w.missed, u.account, u.role <> 'member' AND u.deactivated_at IS NULL
               FROM webhooks w JOIN users u ON u.id = w.created_by WHERE w.id = ?1 AND w.kind = 'outgoing'";
    let read = |r: &Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?));
    let webhook = tx.prepare_cached(sql)?.query_row([id], read).optional()?;
    let Some((url, secret, cursor, missed, maker, works)): Option<(String, String, i64, bool, Option<Uid>, bool)> =
        webhook
    else {
        return Ok(Due::Gone);
    };
    let newest = newest_seq(tx)?;
    let before: i64 = tx.query_row("SELECT coalesce(min(seq), 1) - 1 FROM events", [], |r| r.get(0))?;
    if cursor > newest || cursor < before {
        // Written down before anything is sent: new events would make a place of later one that counts again.
        return Ok(Due::Reset { seq: before, lost: cursor < before });
    }
    let sql = format!(
        "SELECT e.seq, e.at, e.type, e.payload FROM events e WHERE e.seq > ?1 AND {FOR_WEBHOOKS} ORDER BY e.seq LIMIT 1"
    );
    let read = |r: &Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
    let next = tx.prepare_cached(&sql)?.query_row([cursor.max(seen)], read).optional()?;
    let Some((seq, at, kind, payload)): Option<(i64, i64, String, String)> = next else {
        return Ok(Due::Nothing { seq: newest });
    };
    if !works {
        return Ok(Due::Stopped { seq: newest });
    }
    let (channel, user) = about(tx, &kind, &payload)?;
    let event = frame_text(seq, &kind, at, &payload);
    let workspace = workspace(tx)?;
    Ok(Due::Send(Box::new(Delivery { seq, at: Time(at), event, workspace, missed, channel, user, url, secret, maker })))
}

/// The channel and the person or bot of an event. What an older version has written may have no such place: then it says nobody.
fn about(tx: &Transaction, kind: &str, payload: &str) -> Result<(Option<Channel>, Option<User>)> {
    let data: Value = serde_json::from_str(payload)?;
    let id = |path: &str| data.pointer(path).and_then(Value::as_i64);
    let channel_id = id("/message/channel_id").or(id("/channel_id")).or(id("/channel/id"));
    let channel = match channel_id {
        Some(id) => super::channels::public_channel(tx, id)?,
        None => None,
    };
    let user_id = match kind {
        "message.created" | "message.updated" | "message.deleted" => id("/message/user_id"),
        "reaction.added" | "reaction.removed" | "member.joined" | "member.left" => id("/user_id"),
        "channel.created" => channel.as_ref().map(|channel| channel.created_by),
        _ => None,
    };
    let user = match user_id.map(|id| user(tx, &UserRef::Id(id))) {
        Some(Err(Error::Api(_))) | None => None,
        Some(user) => Some(user?),
    };
    Ok((channel, user))
}

/// Only what it will actually send, never a private event just because it has a higher sequence number.
pub fn waiting_for(tx: &Transaction, id: i64) -> Result<i64> {
    Ok(backlog(tx, id)?.0)
}

fn backlog(tx: &Transaction, id: i64) -> Result<(i64, Option<i64>)> {
    let sql = format!(
        "SELECT count(*), min(e.at) FROM events e
         WHERE e.seq > (SELECT cursor_seq FROM webhooks WHERE id = ?1) AND {FOR_WEBHOOKS}"
    );
    Ok(tx.prepare_cached(&sql)?.query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?)
}

/// Only the live ids and their current failures. The account poll must not count queued events.
#[cfg(target_arch = "wasm32")]
pub fn webhook_warnings(tx: &Transaction) -> Result<Vec<(i64, bool)>> {
    let mut statement = tx.prepare_cached("SELECT id, tries > 0 FROM webhooks LIMIT ?1")?;
    let hooks = statement
        .query_map([crate::webhooks::MOST + 1], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<QueryResult<Vec<_>>>()?;
    if hooks.len() > crate::webhooks::MOST as usize {
        return Err(Error::Value);
    }
    Ok(hooks)
}

pub struct WebhookQueue {
    pub id: i64,
    pub failing: bool,
    pub waiting: u64,
    pub oldest: Option<Time>,
}

/// Only ids and counts, never names, addresses or the contents of events.
pub fn webhook_queues(tx: &Transaction) -> Result<Vec<WebhookQueue>> {
    // Bound the combined scans, including private events filtered out of the totals.
    #[cfg(target_arch = "wasm32")]
    if tx.prepare_cached("SELECT 1 FROM webhooks LIMIT 1 OFFSET ?1")?.exists([crate::webhooks::MOST])?
        || tx
            .prepare_cached(
                "SELECT 1 FROM webhooks w CROSS JOIN events e
            WHERE w.kind = 'outgoing' AND e.seq > w.cursor_seq LIMIT 1 OFFSET 10000",
            )?
            .exists([])?
    {
        return Err(Error::Value);
    }
    let mut all = tx.prepare_cached("SELECT id, tries > 0, kind = 'outgoing' FROM webhooks ORDER BY id")?;
    let hooks = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<QueryResult<Vec<_>>>()?;
    let mut queues = Vec::with_capacity(hooks.len());
    for (id, failing, outgoing) in hooks {
        let (waiting, oldest) = if outgoing { backlog(tx, id)? } else { (0, None) };
        queues.push(WebhookQueue { id, failing, waiting: waiting as u64, oldest: oldest.map(Time) });
    }
    Ok(queues)
}

/// The last failure stays visible after a recovery. Only a fixed word, never a reply or an address.
pub fn webhook_failed(tx: &Transaction, id: i64, at: Time, reason: &'static str) -> Result<()> {
    let sql = "UPDATE webhooks SET failed_at = ?2, reason = ?3, tries = tries + 1 WHERE id = ?1";
    tx.prepare_cached(sql)?.execute(params![id, at.0, reason])?;
    Ok(())
}

pub fn webhook_tries(tx: &Transaction, id: i64) -> Result<Option<i64>> {
    let mut before = tx.prepare_cached("SELECT tries FROM webhooks WHERE id = ?1 AND tries > 0")?;
    Ok(before.query_row([id], |r| r.get(0)).optional()?)
}

/// Count only on confirmed recovery. Never let a backlog hold up or roll back the delivery.
#[cfg(target_arch = "wasm32")]
pub fn webhook_recovery(tx: &Transaction, seq: i64) -> Result<Option<i64>> {
    // shortcut: omit waiting beyond one page, revisit with indexed audience counts.
    let last = newest_seq(tx)?;
    if last > seq.saturating_add(HEAD_PAGE) {
        return Ok(None);
    }
    let sql = format!("SELECT count(*) FROM events e WHERE e.seq > ?1 AND e.seq <= ?2 AND {FOR_WEBHOOKS}");
    Ok(Some(tx.query_row(&sql, [seq, last], |r| r.get(0))?))
}

/// A post came in or an event went out. Gives the length of a run of failures that ended, and how many still wait.
pub fn delivered(tx: &Transaction, id: i64, at: Time, seq: Option<i64>) -> Result<Option<(i64, i64)>> {
    let tries = webhook_tries(tx, id)?;
    record_delivery(tx, id, at, seq)?;
    tries.map(|tries| Ok((tries, if seq.is_some() { waiting_for(tx, id)? } else { 0 }))).transpose()
}

/// Record the answer without counting the entire remaining queue on a Worker alarm.
pub fn record_delivery(tx: &Transaction, id: i64, at: Time, seq: Option<i64>) -> Result<()> {
    // The clean-up can have moved past this event while it was on its way. Never take that back.
    let sql = "UPDATE webhooks SET arrived_at = ?2, tries = 0,
                 missed = CASE WHEN cursor_seq < ?3 THEN FALSE ELSE missed END,
                 cursor_seq = CASE WHEN cursor_seq < ?3 THEN ?3 ELSE cursor_seq END
               WHERE id = ?1";
    tx.prepare_cached(sql)?.execute(params![id, at.0, seq])?;
    Ok(())
}

/// The webhook goes on behind this event, and something up to it did not arrive.
pub fn passed_over(tx: &Transaction, id: i64, seq: i64, reset: bool) -> Result<bool> {
    let sql = "UPDATE webhooks SET cursor_seq = ?2, missed = TRUE WHERE id = ?1 AND (?3 OR cursor_seq < ?2)";
    Ok(tx.prepare_cached(sql)?.execute(params![id, seq, reset])? != 0)
}

/// The events before this one go. Count each webhook's share before removing them, in the same transaction.
pub(super) fn leave_behind(tx: &Transaction, out: &mut super::Out, first: i64) -> Result<()> {
    // Never truncate the set of affected hooks. The Worker can bound each count by the
    // removal prefix and all counts together by the workspace's webhook limit.
    #[cfg(target_arch = "wasm32")]
    rewind_future(tx)?;
    let sql = format!(
        "SELECT id, cursor_seq < (SELECT min(seq) - 1 FROM events),
           (SELECT count(*) FROM events e WHERE e.seq > w.cursor_seq AND e.seq < ?1 AND {FOR_WEBHOOKS})
         FROM webhooks w WHERE kind = 'outgoing' AND cursor_seq < ?1 - 1"
    );
    let mut all = tx.prepare_cached(&sql)?;
    let behind = all
        .query_map([first], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<QueryResult<Vec<(i64, bool, i64)>>>()?;
    for (id, reset, lost) in behind {
        if reset || lost > 0 {
            out.lost.push((workspace(tx)?.id, id, (!reset).then_some(lost)));
        }
        let sql = "UPDATE webhooks SET cursor_seq = ?2, missed = missed OR ?3 WHERE id = ?1";
        tx.prepare_cached(sql)?.execute(params![id, first - 1, reset || lost > 0])?;
    }
    Ok(())
}
