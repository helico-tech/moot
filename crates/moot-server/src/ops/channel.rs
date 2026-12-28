use moot_api::{
    ApiError, ArchiveChannel, Channel, ChannelKind, ChannelRef, CreateChannel, Done, ErrorCode, EventBody,
    LeaveChannel, List, ListChannels, ListMembers, MarkRead, May, Member, Membership, NewChannelKind, OneChannel,
    OneChat, OneMember, Role, SetNotify, Time, UpdateChannel, User, UserKind, UserRef,
};

use super::{Cx, Page, invalid};
use crate::auth::Caller;
use crate::store::{self, Door, Out, Sent, Transaction};
use crate::{App, text};

pub async fn create(app: &App, cx: &Cx, input: CreateChannel) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    let name = text::channel_name(&input.name).map_err(|e| e.at("name"))?;
    let topic = text::topic(&input.topic).map_err(|e| e.at("topic"))?;
    let kind = match input.kind {
        NewChannelKind::Public => ChannelKind::Public,
        NewChannelKind::Private => ChannelKind::Private,
    };
    let (room, now) = (app.clone(), app.clock.now());
    let channel = app.store.write(move |tx, out| {
        free(tx, &name)?;
        room.may_make(me)?;
        let id = store::add_channel(tx, kind, &name, &topic, me, now)?;
        tell(tx, out, id, |channel| EventBody::ChannelCreated { channel })?;
        enter(tx, out, id, me, me, now)?;
        store::channel_for(tx, id, me)
    });
    Ok(channel.await?)
}

pub async fn list(app: &App, cx: &Cx, input: ListChannels) -> Result<List<Channel>, ApiError> {
    let me = cx.caller()?.id;
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let channels = app.store.read(move |tx| store::channels(tx, me, input.include_archived, page.after, page.most()));
    Ok(page.list(channels.await?, |channel| channel.id))
}

pub async fn show(app: &App, cx: &Cx, input: OneChat) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    let shown = app.store.read(move |tx| {
        let channel = seen(tx, &input.channel, me)?;
        Ok(Channel { message_count: Some(store::message_count(tx, channel.id)?), ..channel })
    });
    Ok(shown.await?)
}

pub async fn update(app: &App, cx: &Cx, input: UpdateChannel) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    let name = input.name.map(|name| text::channel_name(&name)).transpose().map_err(|e| e.at("name"))?;
    let topic = input.topic.map(|topic| text::topic(&topic)).transpose().map_err(|e| e.at("topic"))?;
    let channel = app.store.write(move |tx, out| {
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
    });
    Ok(channel.await?)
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
    use crate::ops::question::{Asked, thousands};

    pub async fn archive(app: &App, cx: &Cx, input: ArchiveChannel) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        let asked = app.store.read(move |tx| {
            let (channel, name) = closable(tx, &input.channel, &caller)?;
            let people = if channel.member_count == 1 { "person" } else { "people" };
            let line = format!("#{name}, {} {people}", thousands(channel.member_count));
            let open = channel.archived_at.is_none();
            Asked::new(ArchiveChannel { channel: ChannelRef::Id(channel.id), ..input }, open.then(|| vec![line]))
        });
        Ok(asked.await?)
    }

    /// Everybody can come back into a public one by themselves.
    pub async fn leave(app: &App, cx: &Cx, input: LeaveChannel) -> Result<Asked, ApiError> {
        let me = cx.caller()?.id;
        let asked = app.store.read(move |tx| {
            let (channel, name) = named(tx, &input.channel, me)?;
            can_be_left(tx, channel.id, &name, me)?;
            Asked::new(LeaveChannel { channel: ChannelRef::Id(channel.id), ..input }, leaving(&channel, &name))
        });
        Ok(asked.await?)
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
    pub async fn add_member(app: &App, cx: &Cx, input: OneMember) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        let asked = app.store.read(move |tx| {
            let (channel, name, user) = addable(tx, &input, &caller)?;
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
        });
        Ok(asked.await?)
    }

    pub async fn remove_member(app: &App, cx: &Cx, input: OneMember) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        let asked = app.store.read(move |tx| {
            let (channel, name, user) = removable(tx, &input, &caller)?;
            let lines = if user.id == caller.id {
                leaving(&channel, &name)
            } else {
                let is_in = store::member(tx, channel.id, user.id)?.is_some();
                let posts = store::webhooks(tx)?
                    .iter()
                    .any(|hook| (hook.user_id, hook.channel_id) == (Some(user.id), Some(channel.id)));
                let stops = posts.then(|| "Its webhook stops until somebody adds the bot again.".into());
                let line = format!("@{}, out of #{name}", user.handle);
                is_in.then(|| std::iter::once(line).chain(stops).collect())
            };
            Asked::new(member(&channel, &user, input.sure), lines)
        });
        Ok(asked.await?)
    }

    fn member(channel: &Channel, user: &User, sure: bool) -> OneMember {
        OneMember { channel: ChannelRef::Id(channel.id), user: UserRef::Id(user.id), sure }
    }
}

pub async fn archive(app: &App, cx: &Cx, input: ArchiveChannel, actor: store::Actor) -> Result<Channel, ApiError> {
    let caller = cx.caller()?.clone();
    let (me, now) = (caller.id, app.clock.now());
    let channel = app.store.write(move |tx, out| {
        let (channel, _) = closable(tx, &input.channel, &caller)?;
        if channel.archived_at.is_some() {
            return Ok(channel);
        }
        store::archive(tx, channel.id, Some(now))?;
        out.note(actor.on("channel", channel.id).in_channel(channel.id));
        tell(tx, out, channel.id, |channel| EventBody::ChannelArchived { channel })?;
        store::channel_for(tx, channel.id, me)
    });
    Ok(channel.await?)
}

pub async fn unarchive(app: &App, cx: &Cx, input: OneChannel, actor: store::Actor) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    let channel = app.store.write(move |tx, out| {
        let channel = seen(tx, &input.channel, me)?;
        if channel.archived_at.is_none() {
            return Ok(channel);
        }
        store::archive(tx, channel.id, None)?;
        out.note(actor.on("channel", channel.id).in_channel(channel.id));
        tell(tx, out, channel.id, |channel| EventBody::ChannelUnarchived { channel })?;
        store::channel_for(tx, channel.id, me)
    });
    Ok(channel.await?)
}

pub async fn join(app: &App, cx: &Cx, input: OneChannel) -> Result<Channel, ApiError> {
    let (me, now) = (cx.caller()?.id, app.clock.now());
    let channel = app.store.write(move |tx, out| {
        let channel = seen(tx, &input.channel, me)?;
        open(channel.name.as_deref(), channel.archived_at.is_some())?;
        if channel.me.is_some() {
            return Ok(channel);
        }
        enter(tx, out, channel.id, me, me, now)?;
        store::channel_for(tx, channel.id, me)
    });
    Ok(channel.await?)
}

pub async fn leave(app: &App, cx: &Cx, input: LeaveChannel) -> Result<Done, ApiError> {
    let me = cx.caller()?.id;
    let left = app.store.write(move |tx, out| {
        let (channel, name) = named(tx, &input.channel, me)?;
        exit(tx, out, channel.id, &name, me, me)
    });
    left.await?;
    Ok(Done {})
}

pub async fn list_members(app: &App, cx: &Cx, input: ListMembers) -> Result<List<Member>, ApiError> {
    let me = cx.caller()?.id;
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let members = app.store.read(move |tx| {
        let channel = store::readable(tx, &input.channel, me)?;
        store::members(tx, channel, page.after, page.most())
    });
    Ok(page.list(members.await?, |member| member.user_id))
}

pub async fn add_member(app: &App, cx: &Cx, input: OneMember) -> Result<Member, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let member = app.store.write(move |tx, out| {
        let (channel, _, user) = addable(tx, &input, &caller)?;
        if let Some(member) = store::member(tx, channel.id, user.id)? {
            return Ok(member);
        }
        enter(tx, out, channel.id, user.id, caller.id, now)?;
        Ok(Member { user_id: user.id, joined_at: now })
    });
    Ok(member.await?)
}

pub async fn remove_member(app: &App, cx: &Cx, input: OneMember, actor: store::Actor) -> Result<Done, ApiError> {
    let caller = cx.caller()?.clone();
    let removed = app.store.write(move |tx, out| {
        let (channel, name, user) = removable(tx, &input, &caller)?;
        exit(tx, out, channel.id, &name, user.id, caller.id)?;
        if !out.events.is_empty() {
            out.note(actor.on("user", user.id).of(user.id).in_channel(channel.id));
        }
        Ok(())
    });
    removed.await?;
    Ok(Done {})
}

pub async fn mark_read(app: &App, cx: &Cx, input: MarkRead) -> Result<Membership, ApiError> {
    let me = cx.caller()?.id;
    let membership = app.store.write(move |tx, out| {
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
                _ => return Err(ApiError::new(ErrorCode::NotFound, "That message is gone.").into()),
            },
        };
        let moved = store::mark_read(tx, id, me, newest)?;
        let membership = store::membership(tx, id, me)?;
        if moved {
            let body = EventBody::ReadUpdated { membership: membership.clone() };
            out.events.push(Sent { channel_id: None, user_id: Some(me), body });
        }
        Ok(membership)
    });
    Ok(membership.await?)
}

pub async fn set_notify(app: &App, cx: &Cx, input: SetNotify) -> Result<Membership, ApiError> {
    let me = cx.caller()?.id;
    let membership = app.store.write(move |tx, out| {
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
    });
    Ok(membership.await?)
}

/// Puts somebody in a channel. The past is not unread for them.
pub fn enter(
    tx: &Transaction,
    out: &mut Out,
    channel_id: i64,
    user_id: i64,
    by_user_id: i64,
    now: Time,
) -> store::Result<()> {
    store::add_member(tx, channel_id, user_id, now)?;
    let channel = store::channel(tx, channel_id)?;
    out.events.push(Sent {
        channel_id: Some(channel_id),
        user_id: Some(user_id),
        body: EventBody::MemberJoined { channel, user_id, by_user_id },
    });
    let membership = store::membership(tx, channel_id, user_id)?;
    out.events.push(Sent { channel_id: None, user_id: Some(user_id), body: EventBody::ReadUpdated { membership } });
    Ok(())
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

/// What a line calls it. A direct message has no name.
pub fn called(tx: &Transaction, channel_id: i64) -> store::Result<String> {
    Ok(store::channel(tx, channel_id)?.name.map_or("a direct message".into(), |name| format!("#{name}")))
}

/// Tells everyone who can read a channel what it is now.
pub fn tell(tx: &Transaction, out: &mut Out, id: i64, body: fn(Channel) -> EventBody) -> store::Result<()> {
    let channel = store::channel(tx, id)?;
    let channel_id = (channel.kind != ChannelKind::Public).then_some(id);
    out.events.push(Sent { channel_id, user_id: None, body: body(channel) });
    Ok(())
}

/// The channel that the caller means, as they see it.
fn seen(tx: &Transaction, channel: &ChannelRef, me: i64) -> store::Result<Channel> {
    store::channel_for(tx, store::readable(tx, channel, me)?, me)
}

/// The same with its name, for what cannot be done to a direct message.
pub fn named(tx: &Transaction, channel: &ChannelRef, me: i64) -> store::Result<(Channel, String)> {
    let channel = seen(tx, channel, me)?;
    let name = channel.name.clone().ok_or_else(|| invalid("This is a direct message."))?;
    Ok((channel, name))
}

/// Fails when the caller only looks at it, or when it is archived. Nobody can look at a direct message that they are not in.
pub fn can_write(tx: &Transaction, channel_id: i64, me: i64) -> store::Result<()> {
    let door = store::door(tx, channel_id, me)?;
    is_in(&door)?;
    Ok(open(door.name.as_deref(), door.is_archived)?)
}

/// Fails when the caller only looks at it.
fn is_in(door: &Door) -> Result<(), ApiError> {
    let name = door.name.as_deref().unwrap_or_default();
    if door.is_in { Ok(()) } else { Err(ApiError::new(ErrorCode::Forbidden, format!("Join #{name} first."))) }
}

/// Fails when it is archived. A direct message never is.
fn open(name: Option<&str>, is_archived: bool) -> Result<(), ApiError> {
    match name {
        Some(name) if is_archived => Err(ApiError::new(ErrorCode::Conflict, format!("#{name} is archived."))),
        _ => Ok(()),
    }
}

/// Fails when a channel has this name, whether the caller may know of it or not: contract.md, section 4, `channel.create`.
fn free(tx: &Transaction, name: &str) -> store::Result<()> {
    if store::is_channel(tx, name)? {
        let text = format!("There is already a channel called #{name}.");
        return Err(ApiError::new(ErrorCode::Conflict, text).at("name").into());
    }
    Ok(())
}
