//! Conversations, who can write in them, and each reader's place.
use std::collections::BTreeSet;

use crate::input::{Page, invalid};
use crate::membership::{enter, seen};
use crate::store::{self, Actor, Door, Out, Sent, Transaction};
use crate::text;
use moot_api::{
    ApiError, Channel, ChannelKind, ChannelRef, CreateChannel, ErrorCode, EventBody, List, ListChannels, ListMembers,
    MarkRead, Member, Membership, NewChannelKind, OneChannel, OneChat, OpenDm, SetNotify, Time, UpdateChannel, UserRef,
};

pub fn create(
    me: i64,
    input: CreateChannel,
    now: Time,
    make: impl FnOnce(&Transaction, &mut Out) -> store::Result<()>,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<Channel>, ApiError> {
    let name = text::channel_name(&input.name).map_err(|e| e.at("name"))?;
    let topic = text::topic(&input.topic).map_err(|e| e.at("topic"))?;
    let kind = match input.kind {
        NewChannelKind::Public => ChannelKind::Public,
        NewChannelKind::Private => ChannelKind::Private,
    };
    Ok(move |tx: &Transaction, out: &mut Out| {
        free(tx, &name)?;
        make(tx, out)?;
        let id = store::add_channel(tx, kind, &name, &topic, me, now)?;
        tell(tx, out, id, |channel| EventBody::ChannelCreated { channel })?;
        enter(tx, out, id, me, me, now)?;
        store::channel_for(tx, id, me)
    })
}

/// The most people in one direct message, whoever opens it included.
const PEOPLE: usize = 8;

pub fn open_dm(
    me: i64,
    input: OpenDm,
    now: Time,
    make: impl FnOnce(&Transaction, &mut Out) -> store::Result<()>,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<Channel>, ApiError> {
    if input.users.is_empty() {
        return Err(invalid("Pick at least one person.").at("users"));
    }
    if input.users.len() > PEOPLE {
        return Err(too_many());
    }
    Ok(move |tx: &Transaction, out: &mut Out| {
        let (id, created) = direct(tx, out, &input.users, me, now)?;
        if created {
            make(tx, out)?;
        }
        store::channel_for(tx, id, me)
    })
}

fn too_many() -> ApiError {
    invalid(format!("At most {PEOPLE} people can be in it, you included.")).at("users")
}

/// Return whether the caller must charge for creation, after checking any first message.
pub(crate) fn direct(
    tx: &Transaction,
    out: &mut Out,
    users: &[UserRef],
    me: i64,
    now: Time,
) -> store::Result<(i64, bool)> {
    let mut people = BTreeSet::from([me]);
    let mut gone = None;
    for user in users {
        let user = store::user(tx, user)?;
        people.insert(user.id);
        gone = gone.or(user.deactivated_at.map(|_| user.name));
    }
    if people.len() > PEOPLE {
        return Err(too_many().into());
    }
    let key = store::dm_key(&people);
    if let Some(id) = store::dm(tx, &key)? {
        return Ok((id, false));
    }
    if let Some(name) = gone {
        return Err(ApiError::new(ErrorCode::Conflict, format!("{name} is deactivated.")).into());
    }
    let id = store::add_dm(tx, &key, me, now)?;
    for &person in &people {
        store::add_member(tx, id, person, now)?;
    }
    tell(tx, out, id, |channel| EventBody::ChannelCreated { channel })?;
    for &person in &people {
        let body = EventBody::ReadUpdated { membership: store::membership(tx, id, person)? };
        out.events.push(Sent { channel_id: None, user_id: Some(person), body });
    }
    Ok((id, true))
}

pub fn list(
    me: i64,
    input: ListChannels,
) -> Result<impl FnOnce(&Transaction) -> store::Result<List<Channel>>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    Ok(move |tx: &Transaction| {
        let items = store::channels(tx, me, input.include_archived, page.after, page.most())?;
        Ok(page.list(items, |channel| channel.id))
    })
}

pub fn update(
    me: i64,
    input: UpdateChannel,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<Channel>, ApiError> {
    let name = input.name.map(|name| text::channel_name(&name)).transpose().map_err(|e| e.at("name"))?;
    let topic = input.topic.map(|topic| text::topic(&topic)).transpose().map_err(|e| e.at("topic"))?;
    Ok(move |tx: &Transaction, out: &mut Out| {
        let (before, old) = named(tx, &input.channel, me)?;
        can_write(tx, before.id, me)?;
        let (name, topic) = (name.unwrap_or_else(|| old.clone()), topic.unwrap_or_else(|| before.topic.clone()));
        if name == old && topic == before.topic {
            return Ok(before);
        }
        if name != old {
            free(tx, &name)?;
        }
        store::update_channel(tx, before.id, &name, &topic)?;
        tell(tx, out, before.id, |channel| EventBody::ChannelUpdated { channel })?;
        store::channel_for(tx, before.id, me)
    })
}

pub fn unarchive(tx: &Transaction, out: &mut Out, me: i64, input: OneChannel, actor: Actor) -> store::Result<Channel> {
    let channel = seen(tx, &input.channel, me)?;
    if channel.archived_at.is_none() {
        return Ok(channel);
    }
    store::archive(tx, channel.id, None)?;
    out.note(actor.on("channel", channel.id).in_channel(channel.id));
    tell(tx, out, channel.id, |channel| EventBody::ChannelUnarchived { channel })?;
    store::channel_for(tx, channel.id, me)
}

pub fn join(tx: &Transaction, out: &mut Out, me: i64, input: OneChannel, now: Time) -> store::Result<Channel> {
    let channel = seen(tx, &input.channel, me)?;
    open(channel.name.as_deref(), channel.archived_at.is_some())?;
    if channel.me.is_some() {
        return Ok(channel);
    }
    enter(tx, out, channel.id, me, me, now)?;
    store::channel_for(tx, channel.id, me)
}

pub fn list_members(
    me: i64,
    input: ListMembers,
) -> Result<impl FnOnce(&Transaction) -> store::Result<List<Member>>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    Ok(move |tx: &Transaction| {
        let channel = store::readable(tx, &input.channel, me)?;
        let items = store::members(tx, channel, page.after, page.most())?;
        Ok(page.list(items, |member| member.user_id))
    })
}

pub fn mark_read(tx: &Transaction, out: &mut Out, me: i64, input: MarkRead) -> store::Result<Membership> {
    let id = store::readable(tx, &input.channel, me)?;
    // An archived one can be read too, and so marked.
    is_in(&store::door(tx, id, me)?)?;
    let newest = match input.message_id {
        None => store::newest_message(tx, id)?,
        Some(message) => match store::channel_of_message(tx, message)? {
            Some(channel) if channel == id => message,
            Some(channel) if store::can_read(tx, channel, me)? => {
                return Err(invalid("That message is in another channel.").at("message_id").into());
            }
            // The same words for one that they may not know of.
            _ => return Err(crate::history::gone().into()),
        },
    };
    let moved = store::mark_read(tx, id, me, newest)?;
    let membership = store::membership(tx, id, me)?;
    if moved {
        let body = EventBody::ReadUpdated { membership: membership.clone() };
        out.events.push(Sent { channel_id: None, user_id: Some(me), body });
    }
    Ok(membership)
}

pub fn set_notify(tx: &Transaction, out: &mut Out, me: i64, input: SetNotify) -> store::Result<Membership> {
    let id = store::readable(tx, &input.channel, me)?;
    // An archived one too: it can be opened again.
    is_in(&store::door(tx, id, me)?)?;
    let changed = store::set_notify(tx, id, me, input.notify)?;
    let membership = store::membership(tx, id, me)?;
    if changed {
        let notify = store::me(tx, me)?.notify;
        let body = EventBody::NotifyUpdated { notify, membership: Some(membership.clone()) };
        out.events.push(Sent { channel_id: None, user_id: Some(me), body });
    }
    Ok(membership)
}

/// Tells everyone who can read a channel what it is now.
pub fn tell(tx: &Transaction, out: &mut Out, id: i64, body: fn(Channel) -> EventBody) -> store::Result<()> {
    let channel = store::channel(tx, id)?;
    let channel_id = (channel.kind != ChannelKind::Public).then_some(id);
    out.events.push(Sent { channel_id, user_id: None, body: body(channel) });
    Ok(())
}

/// The same with its name, for what cannot be done to a direct message.
pub fn named(tx: &Transaction, channel: &ChannelRef, me: i64) -> store::Result<(Channel, String)> {
    let channel = seen(tx, channel, me)?;
    let name = channel.name.clone().ok_or_else(|| invalid("This is a direct message."))?;
    Ok((channel, name))
}

/// Fails when a channel has this name, whether the caller may know of it or not: contract.md, section 4, `channel.create`.
fn free(tx: &Transaction, name: &str) -> store::Result<()> {
    if store::is_channel(tx, name)? {
        let text = format!("There is already a channel called #{name}.");
        return Err(ApiError::new(ErrorCode::Conflict, text).at("name").into());
    }
    Ok(())
}

/// Fails when the caller only looks at it, or when it is archived. Nobody can look at a direct message that they are not in.
pub fn can_write(tx: &Transaction, channel_id: i64, me: i64) -> store::Result<()> {
    let door = store::door(tx, channel_id, me)?;
    is_in(&door)?;
    Ok(open(door.name.as_deref(), door.is_archived)?)
}

/// Fails when the caller only looks at it.
pub fn is_in(door: &Door) -> Result<(), ApiError> {
    let name = door.name.as_deref().unwrap_or_default();
    if door.is_in { Ok(()) } else { Err(ApiError::new(ErrorCode::Forbidden, format!("Join #{name} first."))) }
}

/// Fails when it is archived. A direct message never is.
pub fn open(name: Option<&str>, is_archived: bool) -> Result<(), ApiError> {
    match name {
        Some(name) if is_archived => Err(ApiError::new(ErrorCode::Conflict, format!("#{name} is archived."))),
        _ => Ok(()),
    }
}

pub fn typing(tx: &Transaction, me: i64, input: OneChat) -> store::Result<(EventBody, Vec<i64>)> {
    let channel_id = store::readable(tx, &input.channel, me)?;
    can_write(tx, channel_id, me)?;
    let others = store::members(tx, channel_id, 0, u32::MAX)?.into_iter().map(|one| one.user_id);
    Ok((EventBody::Typing { channel_id, user_id: me }, others.filter(|id| *id != me).collect()))
}
