//! Conversations, who can write in them, and each reader's place.
use crate::input::{Page, invalid};
use crate::store::{self, Door, Out, Sent, Transaction};
use moot_api::{
    ApiError, Channel, ErrorCode, EventBody, List, ListChannels, ListMembers, MarkRead, Member, Membership, OneChat,
    SetNotify,
};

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
