use moot_api::{Event, EventBody, Time};

use super::{QueryResult, Result, Transaction, bind::params};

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
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) maker: Option<crate::limits::Maker>,
    pub events: Vec<Sent>,
    /// Who lost a session or a token: their streams look themselves up again. Accounts in the server's database, users in that of
    /// a workspace.
    pub check: Vec<i64>,
    /// Sessions removed at the per-account limit, not sessions that merely rotated cookies.
    #[cfg(target_arch = "wasm32")]
    pub trimmed: Vec<i64>,
    /// Events lost in the clean-up, to report after commit: workspace, webhook, count.
    pub(super) lost: Vec<(i64, i64, Option<i64>)>,
}

impl Out {
    pub(super) fn save(&self, tx: &Transaction, at: Time) -> Result<Vec<Frame>> {
        let frames = self.events.iter().map(|sent| add_event(tx, sent, at)).collect::<Result<_>>()?;
        if let Some(action) = &self.action {
            action.write(tx, at)?;
        }
        Ok(frames)
    }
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
    pub fn passing(at: Time, body: EventBody, to: Option<Vec<i64>>) -> Result<Self> {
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
            let sql = if tx.is_postgres() {
                "UPDATE events SET payload = jsonb_set(payload::jsonb, '{message}', ?1::text::jsonb)::text
                 WHERE message_id = ?2"
            } else {
                "UPDATE events SET payload = json_set(payload, '$.message', json(?1)) WHERE message_id = ?2"
            };
            tx.execute(sql, params![serde_json::to_string(message)?, message.id])?;
            Some(message.id)
        }
        _ => None,
    };
    // Writers take turns and the newest row always stays, so a rollback leaves no gap in the stream.
    let seq: i64 = tx.query_row(
        "INSERT INTO events (seq, at, type, channel_id, user_id, message_id, payload)
         VALUES ((SELECT coalesce(max(seq), 0) + 1 FROM events), ?1, ?2, ?3, ?4, ?5, ?6) RETURNING seq",
        params![at.0, kind, sent.channel_id, sent.user_id, message_id, payload],
        |r| r.get(0),
    )?;
    let to = match (sent.channel_id, sent.user_id) {
        (None, None) => None,
        (channel_id, user_id) => Some(
            tx.prepare_cached(
                "SELECT user_id FROM members WHERE channel_id = ?1
                 UNION SELECT CAST(?2 AS BIGINT) WHERE ?2 IS NOT NULL",
            )?
            .query_map(params![channel_id, user_id], |r| r.get(0))?
            .collect::<QueryResult<_>>()?,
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

/// `event.list` starts at the newest event without a cursor, and resets there for a lost cursor.
pub fn list_events(tx: &Transaction, user_id: i64, input: moot_api::ListEvents) -> Result<moot_api::EventPage> {
    let moot_api::ListEvents { since, limit } = input;
    let found = match since {
        Some(since) => events_after(tx, user_id, since, limit)?,
        None => None,
    };
    let reset = found.is_none() && since.is_some();
    let Page { frames, seq, more } = match found {
        Some(page) => page,
        None => Page { frames: Vec::new(), seq: newest_seq(tx)?, more: false },
    };
    let items = frames.iter().map(|(_, text)| serde_json::from_str(text)).collect::<serde_json::Result<Vec<_>>>()?;
    Ok(moot_api::EventPage { count: items.len() as u32, items, limit, truncated: more, seq, reset })
}

/// How long an event stays: 30 days.
const KEPT: i64 = 30 * 86_400_000;

/// Up to the first one that is young enough, so that no event is missing between two others. The newest one always stays: its
/// `seq` is where the next one goes on.
pub(super) fn remove_old_events(tx: &Transaction, out: &mut Out, now: Time) -> Result<i64> {
    // Apply the age test *after* taking the prefix, even when timestamps are out of
    // sequence. Keep its last row so a Worker turn can remove at most 128 events.
    let prefix = if cfg!(target_arch = "wasm32") {
        "(SELECT seq, at FROM events ORDER BY seq LIMIT 129) AS prefix"
    } else {
        "events"
    };
    let sql = format!(
        "SELECT coalesce((SELECT seq FROM {prefix} WHERE at > ?1 ORDER BY seq LIMIT 1),
                               (SELECT max(seq) FROM {prefix}), 0)"
    );
    let first: i64 = tx.query_row(&sql, [now.0.saturating_sub(KEPT)], |r| r.get(0))?;
    super::webhooks::leave_behind(tx, out, first)?;
    Ok(tx.execute("DELETE FROM events WHERE seq < ?1", [first])? as i64)
}

/// Only the oldest event can start a removal. A lone event needs no wake.
#[cfg(target_arch = "wasm32")]
pub fn event_expiry(tx: &Transaction) -> Result<Option<Time>> {
    let sql = "SELECT (SELECT at FROM events WHERE seq < (SELECT max(seq) FROM events) ORDER BY seq LIMIT 1)";
    let oldest: Option<i64> = tx.query_row(sql, [], |r| r.get(0))?;
    Ok(oldest.map(|at| Time(at.saturating_add(KEPT))))
}

/// Return the hook.lost fields only to the owner of the committing transaction.
#[cfg(target_arch = "wasm32")]
pub fn expire_events(tx: &Transaction, out: &mut Out, now: Time) -> Result<Vec<(i64, i64, Option<i64>)>> {
    remove_old_events(tx, out, now)?;
    Ok(std::mem::take(&mut out.lost))
}

/// One event far above the newest, and no other: whoever comes with a place from before gets a `reset`.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_over(tx: &Transaction) -> Result<()> {
    // The copy that an upgrade makes is of an older version, and is for a moot of that one.
    let workspace = if matches!(tx, Transaction::Sqlite(conn) if super::version(conn)? < 5) {
        "'name', w.name, 'general_id', w.general_id, 'created_at', w.created_at"
    } else {
        "'id', w.server_id, 'address', w.address, 'name', w.name, 'general_channel_id', w.general_id, 'created_at', w.created_at"
    };
    if tx.is_postgres() {
        return Ok(tx.execute_batch(&format!(
            "INSERT INTO events (seq, at, type, payload)
               SELECT (SELECT coalesce(max(seq), 0) FROM events) + 1000000,
                 floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint, 'workspace.updated',
                 json_build_object('workspace', json_build_object({workspace}))::text FROM workspace w;
             DELETE FROM events WHERE seq < (SELECT max(seq) FROM events);"
        ))?);
    }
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
    let seq = tx.query_row("SELECT coalesce(max(seq), 0) FROM events", [], |r| r.get(0))?;
    Ok(seq)
}

/// `None` when `since` is out of range: some events after it are gone, or it is from a later copy of the database.
pub fn events_after(tx: &Transaction, user_id: i64, since: i64, limit: u32) -> Result<Option<Page>> {
    let newest = newest_seq(tx)?;
    let oldest: i64 = tx.query_row("SELECT coalesce(min(seq), 1) FROM events", [], |r| r.get(0))?;
    if since < oldest - 1 || since > newest {
        return Ok(None);
    }
    let mut frames: Vec<(i64, String)> = tx
        .prepare_cached(
            "SELECT seq, at, type, payload FROM events e
             WHERE e.seq > ?1 AND (
               (e.channel_id IS NULL AND e.user_id IS NULL) OR e.user_id = ?2
               OR e.channel_id IN (SELECT channel_id FROM members WHERE user_id = ?2))
             ORDER BY e.seq LIMIT ?3",
        )?
        .query_map(params![since, user_id, limit + 1], |r| {
            let (seq, at, kind, payload): (i64, i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            Ok((seq, frame_text(seq, &kind, at, &payload)))
        })?
        .collect::<QueryResult<_>>()?;
    // One more than the page has.
    let more = frames.len() > limit as usize;
    frames.truncate(limit as usize);
    let seq = frames.last().filter(|_| more).map_or(newest, |(seq, _)| *seq);
    Ok(Some(Page { frames, seq, more }))
}
