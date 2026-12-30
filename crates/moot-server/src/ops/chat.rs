//! Conversations, who can write in them, and each reader's place.
use std::collections::BTreeSet;

use crate::identity::Caller;
use crate::input::{Page, invalid};
use crate::membership::{enter, seen};
use crate::store::{self, Actor, Door, Out, Sent, Transaction};
use crate::text;
use moot_api::{
    ApiError, ArchiveChannel, Channel, ChannelKind, ChannelRef, CreateChannel, Done, ErrorCode, EventBody,
    LeaveChannel, List, ListChannels, ListMembers, MarkRead, May, Member, Membership, NewChannelKind, OneChannel,
    OneChat, OneMember, OpenDm, Role, SetNotify, Time, UpdateChannel, User, UserKind, UserRef,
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

/// What somebody can archive.
fn closable(tx: &Transaction, channel: &ChannelRef, caller: &Caller) -> store::Result<(Channel, String)> {
    let (channel, name) = named(tx, channel, caller.id)?;
    runs(&channel, &name, caller)?;
    if channel.id == store::workspace(tx)?.general_channel_id {
        let text = format!("Everyone starts in #{name}. It stays open.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok((channel, name))
}

/// Whom somebody can put in a channel, and which. They read all of its past at once, and taking them out does not take that back: so a
/// private one is not for a token that only writes.
fn addable(tx: &Transaction, input: &OneMember, caller: &Caller) -> store::Result<(Channel, String, User)> {
    let (channel, name) = named(tx, &input.channel, caller.id)?;
    can_write(tx, channel.id, caller.id)?;
    if channel.kind == ChannelKind::Private && caller.may < May::Manage {
        return Err(caller.token_may_not().into());
    }
    let user = store::user(tx, &input.user)?;
    if user.deactivated_at.is_some() {
        return Err(ApiError::new(ErrorCode::Conflict, format!("{} is deactivated.", user.name)).into());
    }
    Ok((channel, name, user))
}

/// Whom somebody can take out of a channel, and which. Themselves is the same as `channel.leave`.
fn removable(tx: &Transaction, input: &OneMember, caller: &Caller) -> store::Result<(Channel, String, User)> {
    let (channel, name) = named(tx, &input.channel, caller.id)?;
    let user = store::user(tx, &input.user)?;
    if user.id != caller.id {
        runs(&channel, &name, caller)?;
    }
    can_be_left(tx, channel.id, &name, user.id)?;
    Ok((channel, name, user))
}

/// What the rows that hurt somebody say of themselves: contract.md, section 1, "Asking first".
pub mod asks {
    use super::*;
    use crate::preview::{Asked, thousands};

    pub fn archive(tx: &Transaction, caller: &Caller, input: ArchiveChannel) -> store::Result<Asked> {
        let (channel, name) = closable(tx, &input.channel, caller)?;
        let people = if channel.member_count == 1 { "person" } else { "people" };
        let line = format!("#{name}, {} {people}", thousands(channel.member_count));
        let open = channel.archived_at.is_none();
        Asked::new(ArchiveChannel { channel: ChannelRef::Id(channel.id), ..input }, open.then(|| vec![line]))
    }

    /// Everybody can come back into a public one by themselves.
    pub fn leave(tx: &Transaction, caller: &Caller, input: LeaveChannel) -> store::Result<Asked> {
        let me = caller.id;
        let (channel, name) = named(tx, &input.channel, me)?;
        can_be_left(tx, channel.id, &name, me)?;
        Asked::new(LeaveChannel { channel: ChannelRef::Id(channel.id), ..input }, leaving(&channel, &name))
    }

    /// What it means to go oneself. `None`: they can come back, or are not in it.
    fn leaving(channel: &Channel, name: &str) -> Option<Vec<String>> {
        let hurts = channel.kind == ChannelKind::Private && channel.me.is_some();
        let line = match channel.member_count {
            ..=1 => format!("#{name}. Nobody else is in it. Once you leave, nobody can read it any more."),
            _ => format!("#{name}. You can come back only when someone adds you."),
        };
        hurts.then(|| vec![line])
    }

    /// Everybody can read a public one already.
    pub fn add_member(tx: &Transaction, caller: &Caller, input: OneMember) -> store::Result<Asked> {
        let (channel, name, user) = addable(tx, &input, caller)?;
        let hurts = channel.kind == ChannelKind::Private && store::member(tx, channel.id, user.id)?.is_none();
        let lines = if hurts {
            let reads = match store::message_count(tx, channel.id)? {
                0 => "They can then read what is written in it.".into(),
                1 => "They can then read the one message in it.".into(),
                n => format!("They can then read all {} messages in it.", thousands(n)),
            };
            Some(vec![format!("@{}, into #{name}. {reads}", user.handle)])
        } else {
            None
        };
        Asked::new(member(&channel, &user, input.sure), lines)
    }

    pub fn remove_member(tx: &Transaction, caller: &Caller, input: OneMember) -> store::Result<Asked> {
        let (channel, name, user) = removable(tx, &input, caller)?;
        let lines = if user.id == caller.id {
            leaving(&channel, &name)
        } else {
            let is_in = store::member(tx, channel.id, user.id)?.is_some();
            let posts = store::posts_by_webhook(tx, channel.id, user.id)?;
            let stops = posts.then(|| "Its webhook stops until somebody adds the bot again.".into());
            let line = format!("@{}, out of #{name}", user.handle);
            is_in.then(|| std::iter::once(line).chain(stops).collect())
        };
        Asked::new(member(&channel, &user, input.sure), lines)
    }

    fn member(channel: &Channel, user: &User, sure: bool) -> OneMember {
        OneMember { channel: ChannelRef::Id(channel.id), user: UserRef::Id(user.id), sure }
    }
}

pub fn archive(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: ArchiveChannel,
    actor: Actor,
    now: Time,
) -> store::Result<Channel> {
    let (channel, _) = closable(tx, &input.channel, caller)?;
    if channel.archived_at.is_some() {
        return Ok(channel);
    }
    store::archive(tx, channel.id, Some(now))?;
    out.note(actor.on("channel", channel.id).in_channel(channel.id));
    tell(tx, out, channel.id, |channel| EventBody::ChannelArchived { channel })?;
    store::channel_for(tx, channel.id, caller.id)
}

pub fn leave(tx: &Transaction, out: &mut Out, caller: &Caller, input: LeaveChannel) -> store::Result<Done> {
    let me = caller.id;
    let (channel, name) = named(tx, &input.channel, me)?;
    exit(tx, out, channel.id, &name, me, me)?;
    Ok(Done {})
}

pub fn add_member(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: OneMember,
    now: Time,
) -> store::Result<Member> {
    let (channel, _, user) = addable(tx, &input, caller)?;
    if let Some(member) = store::member(tx, channel.id, user.id)? {
        return Ok(member);
    }
    enter(tx, out, channel.id, user.id, caller.id, now)?;
    Ok(Member { user_id: user.id, joined_at: now })
}

pub fn remove_member(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: OneMember,
    actor: Actor,
) -> store::Result<Done> {
    let (channel, name, user) = removable(tx, &input, caller)?;
    exit(tx, out, channel.id, &name, user.id, caller.id)?;
    if !out.events.is_empty() {
        out.note(actor.on("user", user.id).of(user.id).in_channel(channel.id));
    }
    Ok(Done {})
}

/// Takes somebody out of a channel. Who is not in it stays out of it, and nobody hears of that.
fn exit(
    tx: &Transaction,
    out: &mut Out,
    channel_id: i64,
    name: &str,
    user_id: i64,
    by_user_id: i64,
) -> store::Result<()> {
    can_be_left(tx, channel_id, name, user_id)?;
    if store::member(tx, channel_id, user_id)?.is_none() {
        return Ok(());
    }
    store::remove_member(tx, channel_id, user_id)?;
    let channel = store::channel(tx, channel_id)?;
    out.events.push(Sent {
        channel_id: Some(channel_id),
        user_id: Some(user_id),
        body: EventBody::MemberLeft { channel, user_id, by_user_id },
    });
    Ok(())
}

/// Fails for the channel that everyone is in. A bot did not start there, so it can be taken out again.
fn can_be_left(tx: &Transaction, channel_id: i64, name: &str, user_id: i64) -> store::Result<()> {
    if channel_id == store::workspace(tx)?.general_channel_id
        && store::user(tx, &UserRef::Id(user_id))?.kind != UserKind::Bot
    {
        let text = format!("Everyone starts in #{name}. Nobody can leave it.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

/// Fails for who is no admin and did not make the channel.
fn runs(channel: &Channel, name: &str, caller: &Caller) -> Result<(), ApiError> {
    if caller.role == Role::Member && channel.created_by != caller.id {
        return Err(caller.refusal(format!("Only an admin can do this, or the person who made #{name}.")));
    }
    Ok(())
}
