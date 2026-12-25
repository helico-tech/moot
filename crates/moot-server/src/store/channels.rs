use moot_api::{ApiError, Channel, ChannelKind, ChannelRef, ErrorCode, Member, Membership, Time, Workspace};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::people::notify_of;
use super::{Result, id_in};

/// `None` until it is set up.
pub fn workspace_name(tx: &Transaction) -> Result<Option<String>> {
    Ok(tx.query_row("SELECT nullif(name, '') FROM workspace", [], |r| r.get(0))?)
}

/// Fails until it is set up.
pub fn workspace(tx: &Transaction) -> Result<Workspace> {
    Ok(tx.query_row("SELECT name, general_id, created_at FROM workspace", [], |r| {
        Ok(Workspace { name: r.get(0)?, general_id: r.get(1)?, created_at: Time(r.get(2)?) })
    })?)
}

/// Names the workspace and says where everyone starts.
pub fn name_workspace(tx: &Transaction, name: &str, general_id: i64) -> Result<()> {
    tx.execute("UPDATE workspace SET name = ?1, general_id = ?2", params![name, general_id])?;
    Ok(())
}

pub fn rename_workspace(tx: &Transaction, name: &str) -> Result<()> {
    tx.execute("UPDATE workspace SET name = ?1", [name])?;
    Ok(())
}

/// A public or a private channel, with nobody in it yet.
pub fn add_channel(tx: &Transaction, kind: ChannelKind, name: &str, created_by: i64, now: Time) -> Result<i64> {
    let kind = match kind {
        ChannelKind::Public => "public",
        ChannelKind::Private => "private",
        ChannelKind::Dm => "dm",
    };
    tx.execute(
        "INSERT INTO channels (kind, name, created_by, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![kind, name, created_by, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn add_member(tx: &Transaction, channel_id: i64, user_id: i64, now: Time) -> Result<()> {
    tx.execute(
        "INSERT INTO members (channel_id, user_id, joined_at) VALUES (?1, ?2, ?3)",
        params![channel_id, user_id, now.0],
    )?;
    Ok(())
}

/// The channel that somebody means, when they can read it: it is public, or they are in it. Any other one does not exist for
/// them, whatever their role is.
pub fn readable(tx: &Transaction, channel: &ChannelRef, user_id: i64) -> Result<i64> {
    let (id, name) = match channel {
        ChannelRef::Id(id) => (Some(*id), None),
        ChannelRef::Name(text) => {
            let name = text.trim().to_lowercase();
            (id_in(text), Some(name.strip_prefix('#').map(str::to_string).unwrap_or(name)))
        }
    };
    let sql = "SELECT c.id FROM channels c WHERE (c.id = ?1 OR c.name = ?2) AND (
                 c.kind = 'public' OR EXISTS (SELECT 1 FROM members m WHERE m.channel_id = c.id AND m.user_id = ?3))";
    let id = tx.prepare_cached(sql)?.query_row(params![id, name, user_id], |r| r.get(0)).optional()?;
    let nothing = || ApiError::new(ErrorCode::NotFound, "This conversation doesn’t exist, or you’re not in it.");
    id.ok_or_else(|| nothing().into())
}

/// Who is in a channel and has an id above `after`, the first `most` of them. The deactivated are left out.
pub fn members(tx: &Transaction, channel_id: i64, after: i64, most: u32) -> Result<Vec<Member>> {
    let sql = "SELECT m.user_id, m.joined_at FROM members m JOIN users u ON u.id = m.user_id
               WHERE m.channel_id = ?1 AND m.user_id > ?2 AND u.deactivated_at IS NULL
               ORDER BY m.user_id LIMIT ?3";
    let member = |r: &Row| Ok(Member { user_id: r.get(0)?, joined_at: Time(r.get(1)?) });
    let mut all = tx.prepare_cached(sql)?;
    Ok(all.query_map(params![channel_id, after, most], member)?.collect::<rusqlite::Result<_>>()?)
}

/// What a `Channel` is made from, in the order `channel_of` reads it.
// There is no table of messages yet: nothing has a newest message, and nothing is unread.
const CHANNEL: &str = "c.id, c.kind, c.name, c.topic, c.created_by, c.created_at, c.archived_at,
    (SELECT count(*) FROM members m JOIN users u ON u.id = m.user_id
     WHERE m.channel_id = c.id AND u.deactivated_at IS NULL)";

fn channel_of(r: &Row) -> rusqlite::Result<Channel> {
    let kind = match r.get_ref(1)?.as_str()? {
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
        member_ids: None,
        last_message_id: None,
        last_message_at: None,
        me: None,
    })
}

/// A channel as everyone in it sees it: without `me`.
pub fn channel(tx: &Transaction, channel_id: i64) -> Result<Channel> {
    let sql = format!("SELECT {CHANNEL} FROM channels c WHERE c.id = ?1");
    Ok(tx.prepare_cached(&sql)?.query_row([channel_id], channel_of)?)
}

/// The channels that somebody is in, archived ones too, each with their own place in it.
pub fn channels_of(tx: &Transaction, user_id: i64) -> Result<Vec<Channel>> {
    let sql = format!(
        "SELECT {CHANNEL}, me.last_read_id, me.notify FROM members me JOIN channels c ON c.id = me.channel_id
         WHERE me.user_id = ?1 ORDER BY c.id"
    );
    let mut all = tx.prepare_cached(&sql)?;
    let all = all.query_map([user_id], |r| {
        let channel = channel_of(r)?;
        let me = membership_of(channel.id, r.get(8)?, r.get_ref(9)?.as_str_or_null()?);
        Ok(Channel { me: Some(me), ..channel })
    })?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

/// Somebody's own place in a channel they are in.
pub fn membership(tx: &Transaction, channel_id: i64, user_id: i64) -> Result<Membership> {
    let sql = "SELECT last_read_id, notify FROM members WHERE channel_id = ?1 AND user_id = ?2";
    Ok(tx.prepare_cached(sql)?.query_row([channel_id, user_id], |r| {
        Ok(membership_of(channel_id, r.get(0)?, r.get_ref(1)?.as_str_or_null()?))
    })?)
}

fn membership_of(channel_id: i64, last_read_id: i64, notify: Option<&str>) -> Membership {
    Membership {
        channel_id,
        last_read_id,
        notify: notify.map(notify_of),
        unread_count: 0,
        mention_count: 0,
        unread_thread_ids: Vec::new(),
        counted_to: 0,
    }
}
