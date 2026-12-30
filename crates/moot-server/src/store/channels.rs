use std::collections::BTreeSet;

use moot_api::{ApiError, Channel, ChannelKind, ChannelRef, ErrorCode, Level, Member, Membership, Time, Workspace};

use super::{OptionalExtension, QueryResult, Result, Row, Transaction, bind::params, id_in};

/// `None` until it is set up.
pub fn workspace_name(tx: &Transaction) -> Result<Option<String>> {
    Ok(tx.query_row("SELECT nullif(name, '') FROM workspace", [], |r| r.get(0))?)
}

/// Fails until it is set up.
pub fn workspace(tx: &Transaction) -> Result<Workspace> {
    Ok(tx.query_row("SELECT server_id, address, name, general_id, created_at FROM workspace", [], |r| {
        Ok(Workspace {
            id: r.get(0)?,
            address: r.get(1)?,
            name: r.get(2)?,
            general_channel_id: r.get(3)?,
            created_at: Time(r.get(4)?),
        })
    })?)
}

/// Writes down which workspace of the server this is, for its answers and the addresses of its files. Says whether that is new: then the
/// events that are there have something else in them, or nothing.
pub fn set_place(tx: &Transaction, id: i64, address: &str) -> Result<bool> {
    let sql = "UPDATE workspace SET server_id = ?1, address = ?2
               WHERE server_id IS DISTINCT FROM ?1 OR address IS DISTINCT FROM ?2";
    Ok(tx.execute(sql, params![id, address])? > 0)
}

/// Names a new workspace and says where everyone starts. `now`: that of the server, and not of the file.
pub fn name_workspace(tx: &Transaction, name: &str, general_id: i64, now: Time) -> Result<()> {
    let sql = "UPDATE workspace SET name = ?1, general_id = ?2, created_at = ?3";
    tx.execute(sql, params![name, general_id, now.0])?;
    Ok(())
}

pub fn rename_workspace(tx: &Transaction, name: &str) -> Result<()> {
    tx.execute("UPDATE workspace SET name = ?1", [name])?;
    Ok(())
}

/// A public or a private channel, with nobody in it yet.
pub fn add_channel(
    tx: &Transaction,
    kind: ChannelKind,
    name: &str,
    topic: &str,
    created_by: i64,
    now: Time,
) -> Result<i64> {
    let kind = match kind {
        ChannelKind::Public => "public",
        ChannelKind::Private => "private",
        ChannelKind::Dm => "dm",
    };
    Ok(tx.query_row(
        "INSERT INTO channels (kind, name, topic, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
        params![kind, name, topic, created_by, now.0],
        |r| r.get(0),
    )?)
}

/// What a direct message of these people is known by: contract.md, section 6, "Direct messages".
pub fn dm_key(people: &BTreeSet<i64>) -> String {
    people.iter().map(i64::to_string).collect::<Vec<_>>().join("-")
}

/// The direct message with this `dm_key`, everyone in it: contract.md, section 6, "Direct messages".
pub fn dm(tx: &Transaction, key: &str) -> Result<Option<i64>> {
    let sql = "SELECT id FROM channels WHERE dm_key = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([key], |r| r.get(0)).optional()?)
}

/// A new one, with nobody in it yet.
pub fn add_dm(tx: &Transaction, key: &str, created_by: i64, now: Time) -> Result<i64> {
    let sql = "INSERT INTO channels (kind, dm_key, created_by, created_at) VALUES ('dm', ?1, ?2, ?3) RETURNING id";
    Ok(tx.query_row(sql, params![key, created_by, now.0], |r| r.get(0))?)
}

/// Whether a channel has this name: an archived one too, and one that is not for whoever asks.
pub fn is_channel(tx: &Transaction, name: &str) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM channels WHERE name = ?1")?.exists([name])?)
}

pub fn update_channel(tx: &Transaction, channel_id: i64, name: &str, topic: &str) -> Result<()> {
    tx.execute("UPDATE channels SET name = ?2, topic = ?3 WHERE id = ?1", params![channel_id, name, topic])?;
    Ok(())
}

/// `None` opens it again.
pub fn archive(tx: &Transaction, channel_id: i64, at: Option<Time>) -> Result<()> {
    tx.execute("UPDATE channels SET archived_at = ?2 WHERE id = ?1", params![channel_id, at.map(|at| at.0)])?;
    Ok(())
}

/// They have read all that is there.
pub fn add_member(tx: &Transaction, channel_id: i64, user_id: i64, now: Time) -> Result<()> {
    tx.execute(
        "INSERT INTO members (channel_id, user_id, joined_at, last_read_id)
         VALUES (?1, ?2, ?3, (SELECT coalesce(max(id), 0) FROM messages WHERE channel_id = ?1))",
        params![channel_id, user_id, now.0],
    )?;
    Ok(())
}

/// Their read mark and their notify level go too.
pub fn remove_member(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<()> {
    tx.execute("DELETE FROM members WHERE channel_id = ?1 AND user_id = ?2", [channel_id, user_id])?;
    Ok(())
}

/// Moves their read mark up to this message, and never back. Whether it has moved.
pub fn mark_read(tx: &Transaction, channel_id: i64, user_id: i64, message_id: i64) -> Result<bool> {
    let sql = "UPDATE members SET last_read_id = ?3 WHERE channel_id = ?1 AND user_id = ?2 AND last_read_id < ?3";
    Ok(tx.prepare_cached(sql)?.execute([channel_id, user_id, message_id])? > 0)
}

/// What they hear of this channel. Whether that is another level than before.
pub fn set_notify(tx: &Transaction, channel_id: i64, user_id: i64, level: Level) -> Result<bool> {
    // In the row nothing stands for "their own for all channels".
    let level = match level {
        Level::All => Some("all"),
        Level::Mentions => Some("mentions"),
        Level::None => Some("none"),
        Level::Default => None,
    };
    let sql = "UPDATE members SET notify = ?3 WHERE channel_id = ?1 AND user_id = ?2 AND notify IS DISTINCT FROM ?3";
    Ok(tx.execute(sql, params![channel_id, user_id, level])? > 0)
}

/// Who is notified of a new message, by id: contract.md, section 6, "Who is notified".
pub fn notified(tx: &Transaction, message_id: i64) -> Result<Vec<i64>> {
    let sql = "SELECT u.id FROM messages m
                 JOIN members p ON p.channel_id = m.channel_id JOIN users u ON u.id = p.user_id
               WHERE m.id = ?1 AND u.id <> m.user_id AND u.deactivated_at IS NULL AND u.kind = 'human'
                 AND CASE coalesce(p.notify, u.notify) WHEN 'none' THEN FALSE
                   WHEN 'all' THEN m.thread_id IS NULL OR u.id IN (SELECT user_id FROM mentions WHERE message_id = m.id)
                   ELSE u.id IN (SELECT user_id FROM mentions WHERE message_id = m.id) END
               ORDER BY u.id";
    Ok(tx.prepare_cached(sql)?.query_map([message_id], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// The channel that somebody means, when they can read it: it is public, or they are in it. Any other one does not exist for
/// them, whatever their role is. `@tom` is the direct message of the two, when there is one.
pub fn readable(tx: &Transaction, channel: &ChannelRef, user_id: i64) -> Result<i64> {
    let (id, name) = match (channel, channel.person()) {
        (_, Some(person)) => {
            let people = BTreeSet::from([user_id, super::user(tx, &person)?.id]);
            // Nobody has the id 0.
            (Some(dm(tx, &dm_key(&people))?.unwrap_or(0)), None)
        }
        (ChannelRef::Id(id), None) => (Some(*id), None),
        (ChannelRef::Name(text), None) => {
            let name = text.trim().to_lowercase();
            (id_in(text), Some(name.strip_prefix('#').map(str::to_string).unwrap_or(name)))
        }
    };
    let nothing = || ApiError::new(ErrorCode::NotFound, "This conversation doesn’t exist, or you’re not in it.");
    find(tx, id, name.as_deref(), user_id)?.ok_or_else(|| nothing().into())
}

/// Whether somebody can read a channel: the rule of `readable`.
pub fn can_read(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<bool> {
    Ok(find(tx, Some(channel_id), None, user_id)?.is_some())
}

/// What decides whether somebody can write in a channel.
pub struct Door {
    pub name: Option<String>,
    pub is_in: bool,
    pub is_archived: bool,
}

/// Without the counts of a `Channel`: those take longer the more there is in it.
pub fn door(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<Door> {
    let sql = "SELECT name, archived_at IS NOT NULL,
                 EXISTS (SELECT 1 FROM members WHERE channel_id = ?1 AND user_id = ?2) FROM channels WHERE id = ?1";
    let door = |r: &Row| Ok(Door { name: r.get(0)?, is_archived: r.get(1)?, is_in: r.get(2)? });
    Ok(tx.prepare_cached(sql)?.query_row([channel_id, user_id], door)?)
}

fn find(tx: &Transaction, id: Option<i64>, name: Option<&str>, user_id: i64) -> Result<Option<i64>> {
    let sql = "SELECT c.id FROM channels c WHERE (c.id = CAST(?1 AS BIGINT) OR c.name = ?2) AND (
                 c.kind = 'public' OR EXISTS (SELECT 1 FROM members m WHERE m.channel_id = c.id AND m.user_id = ?3))";
    Ok(tx
        .prepare_cached(sql)?
        .query_row(params![id.map(super::bind::comparison), name, user_id], |r| r.get(0))
        .optional()?)
}

/// Who is in a channel and has an id above `after`, the first `most` of them. The deactivated are left out.
pub fn members(tx: &Transaction, channel_id: i64, after: i64, most: u32) -> Result<Vec<Member>> {
    let sql = "SELECT m.user_id, m.joined_at FROM members m JOIN users u ON u.id = m.user_id
               WHERE m.channel_id = ?1 AND m.user_id > CAST(?2 AS BIGINT) AND u.deactivated_at IS NULL
               ORDER BY m.user_id LIMIT ?3";
    let member = |r: &Row| Ok(Member { user_id: r.get(0)?, joined_at: Time(r.get(1)?) });
    let mut all = tx.prepare_cached(sql)?;
    Ok(all.query_map(params![channel_id, super::bind::comparison(after), most], member)?.collect::<QueryResult<_>>()?)
}

/// `None` when they are not in the channel.
pub fn member(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<Option<Member>> {
    let sql = "SELECT user_id, joined_at FROM members WHERE channel_id = ?1 AND user_id = ?2";
    let member = |r: &Row| Ok(Member { user_id: r.get(0)?, joined_at: Time(r.get(1)?) });
    Ok(tx.prepare_cached(sql)?.query_row([channel_id, user_id], member).optional()?)
}

/// Taking this bot out would also stop an incoming webhook.
pub fn posts_by_webhook(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<bool> {
    let sql = "SELECT 1 FROM webhooks WHERE channel_id = ?1 AND user_id = ?2";
    Ok(tx.prepare_cached(sql)?.exists([channel_id, user_id])?)
}

/// What a `Channel` is made from, in the order `channel_of` reads it.
const CHANNEL: &str = "c.id, c.kind, c.name, c.topic, c.created_by, c.created_at, c.archived_at,
    (SELECT count(*) FROM members m JOIN users u ON u.id = m.user_id
     WHERE m.channel_id = c.id AND u.deactivated_at IS NULL),
    (SELECT max(id) FROM messages WHERE channel_id = c.id),
    (SELECT created_at FROM messages WHERE channel_id = c.id ORDER BY id DESC LIMIT 1), c.dm_key";

/// What a `Membership` is made from, after its channel: contract.md, section 6, "Unread and mention counts".
fn place_columns(tx: &Transaction) -> String {
    let threads = if tx.is_postgres() {
        "coalesce(json_agg(id ORDER BY id)::text, '[]')"
    } else {
        "json_group_array(id ORDER BY id)"
    };
    format!(
        "me.last_read_id, me.notify,
         (SELECT count(*) FROM (SELECT 1 FROM messages
            WHERE channel_id = me.channel_id AND id > me.last_read_id AND thread_id IS NULL
              AND deleted_at IS NULL AND user_id <> me.user_id LIMIT 100) AS unread),
         (SELECT count(*) FROM (SELECT 1 FROM mentions
            WHERE user_id = me.user_id AND channel_id = me.channel_id AND message_id > me.last_read_id LIMIT 100) AS mine),
         (SELECT coalesce(max(id), 0) FROM messages WHERE channel_id = me.channel_id),
         (SELECT {threads} FROM (SELECT DISTINCT m.thread_id AS id
            FROM mentions n JOIN messages m ON m.id = n.message_id
            WHERE n.user_id = me.user_id AND n.channel_id = me.channel_id AND n.message_id > me.last_read_id
              AND m.thread_id IS NOT NULL ORDER BY m.thread_id LIMIT 100) AS threads)"
    )
}

fn channel_of(r: &Row) -> QueryResult<Channel> {
    let kind = match r.text(1)?.as_ref() {
        "public" => ChannelKind::Public,
        "dm" => ChannelKind::Dm,
        _ => ChannelKind::Private,
    };
    Ok(Channel {
        id: r.get(0)?,
        kind,
        name: r.get(2)?,
        topic: r.get(3)?,
        created_by: r.get(4)?,
        created_at: Time(r.get(5)?),
        archived_at: r.get::<_, Option<i64>>(6)?.map(Time),
        member_count: r.get(7)?,
        member_ids: r.optional_text(10)?.map(|key| key.split('-').flat_map(str::parse).collect()),
        last_message_id: r.get(8)?,
        last_message_at: r.get::<_, Option<i64>>(9)?.map(Time),
        message_count: None,
        me: None,
    })
}

/// A channel as everyone in it sees it: without `me`.
pub fn channel(tx: &Transaction, channel_id: i64) -> Result<Channel> {
    let sql = format!("SELECT {CHANNEL} FROM channels c WHERE c.id = ?1");
    Ok(tx.prepare_cached(&sql)?.query_row([channel_id], channel_of)?)
}

/// The same, when it is one that everyone in the workspace may see.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn public_channel(tx: &Transaction, channel_id: i64) -> Result<Option<Channel>> {
    let sql = format!("SELECT {CHANNEL} FROM channels c WHERE c.id = ?1 AND c.kind = 'public'");
    Ok(tx.prepare_cached(&sql)?.query_row([channel_id], channel_of).optional()?)
}

/// The channels that somebody is in, archived ones too, each with their own place in it.
pub fn channels_of(tx: &Transaction, user_id: i64) -> Result<Vec<Channel>> {
    let sql = format!(
        "SELECT {CHANNEL}, {} FROM members me JOIN channels c ON c.id = me.channel_id
         WHERE me.user_id = ?1 ORDER BY c.id",
        place_columns(tx)
    );
    Ok(tx.prepare_cached(&sql)?.query_map([user_id], channel_and_place)?.collect::<QueryResult<_>>()?)
}

/// The channels that somebody can read and that have an id above `after`, the first `most` of them: those of `readable`.
pub fn channels(tx: &Transaction, user_id: i64, archived: bool, after: i64, most: u32) -> Result<Vec<Channel>> {
    let sql = format!(
        "SELECT {CHANNEL}, {}
         FROM channels c LEFT JOIN members me ON me.channel_id = c.id AND me.user_id = ?1
         WHERE (c.kind = 'public' OR me.user_id IS NOT NULL) AND (?2 OR c.archived_at IS NULL) AND c.id > CAST(?3 AS BIGINT)
         ORDER BY c.id LIMIT ?4",
        place_columns(tx)
    );
    let mut all = tx.prepare_cached(&sql)?;
    Ok(all
        .query_map(params![user_id, archived, super::bind::comparison(after), most], channel_and_place)?
        .collect::<QueryResult<_>>()?)
}

/// A channel as one person sees it: with their own place, when they are in it.
pub fn channel_for(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<Channel> {
    let sql = format!(
        "SELECT {CHANNEL}, {}
         FROM channels c LEFT JOIN members me ON me.channel_id = c.id AND me.user_id = ?2 WHERE c.id = ?1",
        place_columns(tx)
    );
    Ok(tx.prepare_cached(&sql)?.query_row([channel_id, user_id], channel_and_place)?)
}

/// What `CHANNEL` and `place_columns` make. Without a read mark they are not a member.
fn channel_and_place(r: &Row) -> QueryResult<Channel> {
    let channel = channel_of(r)?;
    let is_in = r.get::<_, Option<i64>>(11)?.is_some();
    let me = is_in.then(|| place_of(channel.id, r, 11)).transpose()?;
    Ok(Channel { me, ..channel })
}

/// Somebody's own place in a channel they are in.
pub fn membership(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<Membership> {
    let sql = format!("SELECT {} FROM members me WHERE me.channel_id = ?1 AND me.user_id = ?2", place_columns(tx));
    Ok(tx.prepare_cached(&sql)?.query_row([channel_id, user_id], |r| place_of(channel_id, r, 0))?)
}

/// `place_columns`, from this column on.
fn place_of(channel_id: i64, r: &Row, at: usize) -> QueryResult<Membership> {
    Ok(Membership {
        channel_id,
        last_read_id: r.get(at)?,
        notify: match r.optional_text(at + 1)?.as_deref() {
            None => Level::Default,
            Some("all") => Level::All,
            Some("none") => Level::None,
            Some(_) => Level::Mentions,
        },
        unread_count: r.get(at + 2)?,
        mention_count: r.get(at + 3)?,
        unread_thread_ids: r.json(at + 5)?,
        counted_to: r.get(at + 4)?,
    })
}
