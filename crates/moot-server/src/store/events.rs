use moot_api::{Event, EventBody, Time};
use rusqlite::{Transaction, params};

use super::Result;

/// An event to store, and who gets it: nobody named is everyone, a channel is its members, a user is that user too.
#[derive(Debug)]
pub struct Sent {
    pub channel_id: Option<i64>,
    pub user_id: Option<i64>,
    pub body: EventBody,
}

impl Sent {
    pub fn to_everyone(body: EventBody) -> Self {
        Self { channel_id: None, user_id: None, body }
    }
}

/// What a write leaves behind.
#[derive(Debug, Default)]
pub struct Out {
    pub(super) action: Option<super::actions::Change>,
    pub events: Vec<Sent>,
    /// Who lost a session or a token: their streams look themselves up again. Accounts in the server's database, users in that of
    /// a workspace.
    pub check: Vec<i64>,
    /// Events lost in the clean-up, to report after commit: workspace, webhook, count.
    pub(super) lost: Vec<(i64, i64, Option<i64>)>,
}

/// What an open stream hears.
#[derive(Debug)]
pub enum Live {
    Event(Frame),
    /// This one looks itself up again: see [`Out::check`].
    Check(i64),
}

/// An event, as every stream sends it.
#[derive(Debug)]
pub struct Frame {
    /// `None`: it is not stored, and only who listens now hears it.
    pub seq: Option<i64>,
    pub text: String,
    /// `None`: everyone.
    to: Option<Vec<i64>>,
}

impl Frame {
    pub(super) fn passing(at: Time, body: EventBody, to: Option<Vec<i64>>) -> Result<Self> {
        Ok(Self { seq: None, text: serde_json::to_string(&Event { seq: None, at, body })?, to })
    }

    pub fn is_for(&self, user_id: i64) -> bool {
        self.to.as_ref().is_none_or(|to| to.contains(&user_id))
    }
}

/// The payload goes out as it is stored, never through today's types, so an event of an older version cannot fail.
pub(super) fn frame_text(seq: i64, kind: &str, at: i64, payload: &str) -> String {
    format!(r#"{{"seq":{seq},"type":"{kind}","at":{at},"data":{payload}}}"#)
}

pub(super) fn add_event(tx: &Transaction, sent: &Sent, at: Time) -> Result<Frame> {
    let body = serde_json::to_value(&sent.body)?;
    let kind = body["type"].as_str().unwrap_or_default();
    let payload = body["data"].to_string();
    let message_id = match &sent.body {
        EventBody::MessageCreated { message, .. } => Some(message.id),
        EventBody::MessageUpdated { message, .. } | EventBody::MessageDeleted { message, .. } => {
            // Whoever reads the older events of this message later finds what it says now, and never its old text.
            tx.execute(
                "UPDATE events SET payload = json_set(payload, '$.message', json(?1)) WHERE message_id = ?2",
                params![serde_json::to_string(message)?, message.id],
            )?;
            Some(message.id)
        }
        _ => None,
    };
    tx.execute(
        "INSERT INTO events (at, type, channel_id, user_id, message_id, payload) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![at.0, kind, sent.channel_id, sent.user_id, message_id, payload],
    )?;
    let seq = tx.last_insert_rowid();
    let to = match (sent.channel_id, sent.user_id) {
        (None, None) => None,
        (channel_id, user_id) => Some(
            tx.prepare_cached(
                "SELECT user_id FROM members WHERE channel_id = ?1 UNION SELECT ?2 WHERE ?2 IS NOT NULL",
            )?
            .query_map(params![channel_id, user_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?,
        ),
    };
    Ok(Frame { seq: Some(seq), text: frame_text(seq, kind, at.0, &payload), to })
}

/// Stored events that one person may see, oldest first.
#[derive(Debug)]
pub struct Page {
    /// Each with its `seq`.
    pub frames: Vec<(i64, String)>,
    /// How far this page looked: where the next one starts.
    pub seq: i64,
    /// Whether there is another page.
    pub more: bool,
}

/// How long an event stays: 30 days.
const KEPT: i64 = 30 * 86_400_000;

/// Up to the first one that is young enough, so that no event is missing between two others. The newest one always stays: its
/// `seq` is where the next one goes on.
pub(super) fn remove_old_events(tx: &Transaction, out: &mut Out, now: Time) -> Result<i64> {
    let sql = "SELECT ifnull((SELECT seq FROM events WHERE at > ?1 ORDER BY seq LIMIT 1), (SELECT ifnull(max(seq), 0) FROM events))";
    let first: i64 = tx.query_row(sql, [now.0 - KEPT], |r| r.get(0))?;
    super::webhooks::leave_behind(tx, out, first)?;
    Ok(tx.execute("DELETE FROM events WHERE seq < ?1", [first])? as i64)
}

/// One event far above the newest, and no other: whoever comes with a place from before gets a `reset`.
pub fn start_over(tx: &Transaction) -> Result<()> {
    // The copy that an upgrade makes is of an older version, and is for a moot of that one.
    let workspace = if super::version(tx)? < 5 {
        "'name', w.name, 'general_id', w.general_id, 'created_at', w.created_at"
    } else {
        "'id', w.server_id, 'address', w.address, 'name', w.name, 'general_channel_id', w.general_id, 'created_at', w.created_at"
    };
    Ok(tx.execute_batch(&format!(
        "INSERT INTO events (seq, at, type, payload)
           SELECT ifnull(max(e.seq), 0) + 1000000, CAST(unixepoch('subsec') * 1000 AS INTEGER), 'workspace.updated',
             json_object('workspace', json_object({workspace}))
           FROM workspace w LEFT JOIN events e;
         DELETE FROM events WHERE seq < (SELECT max(seq) FROM events);"
    ))?)
}

/// The place of the newest event; 0 when there is none.
pub fn newest_seq(tx: &Transaction) -> Result<i64> {
    Ok(tx.query_row("SELECT ifnull(max(seq), 0) FROM events", [], |r| r.get(0))?)
}

/// `None` when `since` is out of range: some events after it are gone, or it is from a later copy of the database.
pub fn events_after(tx: &Transaction, user_id: i64, since: i64, limit: u32) -> Result<Option<Page>> {
    let newest = newest_seq(tx)?;
    let oldest: i64 = tx.query_row("SELECT ifnull(min(seq), 1) FROM events", [], |r| r.get(0))?;
    if since < oldest - 1 || since > newest {
        return Ok(None);
    }
    let mut frames: Vec<(i64, String)> = tx
        .prepare_cached(
            "SELECT seq, at, type, payload FROM events e
             WHERE e.seq > :since AND (
               (e.channel_id IS NULL AND e.user_id IS NULL) OR e.user_id = :me
               OR e.channel_id IN (SELECT channel_id FROM members WHERE user_id = :me))
             ORDER BY e.seq LIMIT :limit",
        )?
        .query_map(rusqlite::named_params! { ":since": since, ":me": user_id, ":limit": limit + 1 }, |r| {
            let (seq, at, kind, payload): (i64, i64, String, String) = r.try_into()?;
            Ok((seq, frame_text(seq, &kind, at, &payload)))
        })?
        .collect::<rusqlite::Result<_>>()?;
    // One more than the page has.
    let more = frames.len() > limit as usize;
    frames.truncate(limit as usize);
    let seq = frames.last().filter(|_| more).map_or(newest, |(seq, _)| *seq);
    Ok(Some(Page { frames, seq, more }))
}
