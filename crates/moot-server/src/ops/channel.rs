use moot_api::{ApiError, EventBody, List, ListMembers, Member, Time};

use super::{Cx, Page};
use crate::App;
use crate::store::{self, Out, Sent, Transaction};

pub async fn members(app: &App, cx: &Cx, input: ListMembers) -> Result<List<Member>, ApiError> {
    let me = cx.caller()?.id;
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let members = app.store.read(move |tx| {
        let channel = store::readable(tx, &input.channel, me)?;
        store::members(tx, channel, page.after, page.most())
    });
    Ok(page.list(members.await?, |member| member.user_id))
}

/// Puts somebody in a channel. The past is not unread for them.
pub fn join(
    tx: &Transaction,
    out: &mut Out,
    channel_id: i64,
    user_id: i64,
    by_id: i64,
    now: Time,
) -> store::Result<()> {
    store::add_member(tx, channel_id, user_id, now)?;
    let channel = store::channel(tx, channel_id)?;
    out.events.push(Sent {
        channel_id: Some(channel_id),
        user_id: Some(user_id),
        body: EventBody::MemberJoined { channel, user_id, by_id },
    });
    let membership = store::membership(tx, channel_id, user_id)?;
    out.events.push(Sent { channel_id: None, user_id: Some(user_id), body: EventBody::ReadUpdated { membership } });
    Ok(())
}
