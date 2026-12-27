use moot_api::{ApiError, ErrorCode, Time, Webhook, WebhookKind};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::events::frame_text;
use super::{Error, Result, newest_seq};

/// What the two kinds have that the other has not.
pub enum Way<'a> {
    Incoming { channel_id: i64, user_id: i64, hash: &'a [u8; 32] },
    Outgoing { url: &'a str, secret: &'a str },
}

/// An outgoing one starts behind the newest event.
pub fn add_webhook(tx: &Transaction, name: &str, way: Way, created_by: i64, now: Time) -> Result<Webhook> {
    match way {
        Way::Incoming { channel_id, user_id, hash } => tx.execute(
            "INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
             VALUES ('incoming', ?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, channel_id, user_id, hash, created_by, now.0],
        )?,
        Way::Outgoing { url, secret } => tx.execute(
            "INSERT INTO webhooks (kind, name, url, secret, cursor_seq, created_by, created_at)
             VALUES ('outgoing', ?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, url, secret, newest_seq(tx)?, created_by, now.0],
        )?,
    };
    webhook(tx, tx.last_insert_rowid())
}

/// What a `Webhook` is made from, in the order `webhook_of` reads it.
const WEBHOOK: &str = "id, kind, name, channel_id, user_id, url, created_by, created_at";

fn webhook_of(r: &Row) -> rusqlite::Result<Webhook> {
    Ok(Webhook {
        id: r.get(0)?,
        kind: if r.get_ref(1)?.as_str()? == "incoming" { WebhookKind::Incoming } else { WebhookKind::Outgoing },
        name: r.get(2)?,
        channel_id: r.get(3)?,
        user_id: r.get(4)?,
        // The whole address is often a secret itself.
        host: r.get_ref(5)?.as_str_or_null()?.and_then(|url| Some(reqwest::Url::parse(url).ok()?.host_str()?.into())),
        created_by: r.get(6)?,
        created_at: Time(r.get(7)?),
    })
}

/// All of them, the oldest first.
pub fn webhooks(tx: &Transaction) -> Result<Vec<Webhook>> {
    let mut all = tx.prepare_cached(&format!("SELECT {WEBHOOK} FROM webhooks ORDER BY id"))?;
    Ok(all.query_map([], webhook_of)?.collect::<rusqlite::Result<_>>()?)
}

pub fn webhook(tx: &Transaction, id: i64) -> Result<Webhook> {
    let sql = format!("SELECT {WEBHOOK} FROM webhooks WHERE id = ?1");
    let webhook = tx.prepare_cached(&sql)?.query_row([id], webhook_of).optional()?;
    webhook.ok_or_else(|| Error::Api(ApiError::new(ErrorCode::NotFound, "That webhook doesn’t exist.")))
}

pub fn remove_webhook(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM webhooks WHERE id = ?1", [id])?;
    Ok(())
}

/// Whether this is the bot that the messages of an incoming webhook are from.
pub fn is_bot_of_webhook(tx: &Transaction, user_id: i64) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM webhooks WHERE user_id = ?1")?.exists([user_id])?)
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
    Ok(all.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// What an outgoing webhook has to do now.
#[derive(Debug, PartialEq)]
pub enum Due {
    /// It has been deleted.
    Gone,
    /// Nothing up to this event.
    Nothing { seq: i64 },
    /// Its place is behind this event now, and nothing is sent: whoever made it is no active admin any more, or its old place was of a
    /// later copy of the database.
    Skip { seq: i64 },
    /// Post this event, as the stream sends it.
    Send { seq: i64, kind: String, body: String, url: String, secret: String },
}

/// The next event for this webhook: one of a public channel, or one for everyone. When some of the events behind its place are gone,
/// or the place is from a later copy of the database, it goes on from the oldest there is. `seen`: up to where the last look found
/// nothing, so that the next one is short, however long nobody writes in a public channel.
pub fn next_for(tx: &Transaction, id: i64, seen: i64) -> Result<Due> {
    let sql = "SELECT w.url, w.secret, w.cursor_seq, u.role <> 'member' AND u.deactivated_at IS NULL
               FROM webhooks w JOIN users u ON u.id = w.created_by WHERE w.id = ?1 AND w.kind = 'outgoing'";
    let webhook = tx.prepare_cached(sql)?.query_row([id], |r| r.try_into()).optional()?;
    let Some((url, secret, cursor, works)): Option<(String, String, i64, bool)> = webhook else {
        return Ok(Due::Gone);
    };
    let newest = newest_seq(tx)?;
    if cursor > newest {
        // Written down before anything is sent: new events would make the old place one that counts again.
        return Ok(Due::Skip { seq: 0 });
    }
    // Older than the oldest one needs nothing: what comes next is the oldest.
    let after = cursor.max(seen);
    let next = tx
        .prepare_cached(
            "SELECT e.seq, e.at, e.type, e.payload FROM events e
             WHERE e.seq > ?1 AND ((e.channel_id IS NULL AND e.user_id IS NULL)
               OR e.channel_id IN (SELECT id FROM channels WHERE kind = 'public'))
             ORDER BY e.seq LIMIT 1",
        )?
        .query_row([after], |r| r.try_into())
        .optional()?;
    let Some((seq, at, kind, payload)): Option<(i64, i64, String, String)> = next else {
        return Ok(Due::Nothing { seq: newest });
    };
    if !works {
        return Ok(Due::Skip { seq: newest });
    }
    Ok(Due::Send { seq, body: frame_text(seq, &kind, at, &payload), kind, url, secret })
}

/// Everything up to this event is dealt with.
pub fn move_cursor(tx: &Transaction, id: i64, seq: i64) -> Result<()> {
    tx.prepare_cached("UPDATE webhooks SET cursor_seq = ?2 WHERE id = ?1")?.execute([id, seq])?;
    Ok(())
}
