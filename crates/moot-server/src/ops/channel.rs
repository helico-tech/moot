use moot_api::{
    ApiError, ArchiveChannel, Channel, CreateChannel, Done, LeaveChannel, List, ListChannels, ListMembers, MarkRead,
    Member, Membership, OneChannel, OneChat, OneMember, SetNotify, UpdateChannel,
};

use super::Cx;
use crate::App;
use crate::chat;
pub use crate::chat::{can_write, named};
pub use crate::membership::enter;
use crate::membership::show_channel;
use crate::store::{self, Transaction};

pub async fn create(app: &App, cx: &Cx, input: CreateChannel) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.write(chat::create(me, input, app.clock.now(), app.maker(me))?).await?)
}

pub async fn list(app: &App, cx: &Cx, input: ListChannels) -> Result<List<Channel>, ApiError> {
    Ok(app.store.read(chat::list(cx.caller()?.id, input)?).await?)
}

pub async fn show(app: &App, cx: &Cx, input: OneChat) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    let shown = app.store.read(move |tx| show_channel(tx, &input.channel, me));
    Ok(shown.await?)
}

pub async fn update(app: &App, cx: &Cx, input: UpdateChannel) -> Result<Channel, ApiError> {
    Ok(app.store.write(chat::update(cx.caller()?.id, input)?).await?)
}

pub mod asks {
    use super::*;
    use crate::preview::Asked;

    pub async fn archive(app: &App, cx: &Cx, input: ArchiveChannel) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        Ok(app.store.read(move |tx| chat::asks::archive(tx, &caller, input)).await?)
    }

    pub async fn leave(app: &App, cx: &Cx, input: LeaveChannel) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        Ok(app.store.read(move |tx| chat::asks::leave(tx, &caller, input)).await?)
    }

    pub async fn add_member(app: &App, cx: &Cx, input: OneMember) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        Ok(app.store.read(move |tx| chat::asks::add_member(tx, &caller, input)).await?)
    }

    pub async fn remove_member(app: &App, cx: &Cx, input: OneMember) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        Ok(app.store.read(move |tx| chat::asks::remove_member(tx, &caller, input)).await?)
    }
}

pub async fn archive(app: &App, cx: &Cx, input: ArchiveChannel, actor: store::Actor) -> Result<Channel, ApiError> {
    let caller = cx.caller()?.clone();
    let now = app.clock.now();
    Ok(app.store.write(move |tx, out| chat::archive(tx, out, &caller, input, actor, now)).await?)
}

pub async fn unarchive(app: &App, cx: &Cx, input: OneChannel, actor: store::Actor) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.write(move |tx, out| chat::unarchive(tx, out, me, input, actor)).await?)
}

pub async fn join(app: &App, cx: &Cx, input: OneChannel) -> Result<Channel, ApiError> {
    let (me, now) = (cx.caller()?.id, app.clock.now());
    Ok(app.store.write(move |tx, out| chat::join(tx, out, me, input, now)).await?)
}

pub async fn leave(app: &App, cx: &Cx, input: LeaveChannel) -> Result<Done, ApiError> {
    let caller = cx.caller()?.clone();
    Ok(app.store.write(move |tx, out| chat::leave(tx, out, &caller, input)).await?)
}

pub async fn list_members(app: &App, cx: &Cx, input: ListMembers) -> Result<List<Member>, ApiError> {
    Ok(app.store.read(chat::list_members(cx.caller()?.id, input)?).await?)
}

pub async fn add_member(app: &App, cx: &Cx, input: OneMember) -> Result<Member, ApiError> {
    let caller = cx.caller()?.clone();
    let now = app.clock.now();
    Ok(app.store.write(move |tx, out| chat::add_member(tx, out, &caller, input, now)).await?)
}

pub async fn remove_member(app: &App, cx: &Cx, input: OneMember, actor: store::Actor) -> Result<Done, ApiError> {
    let caller = cx.caller()?.clone();
    Ok(app.store.write(move |tx, out| chat::remove_member(tx, out, &caller, input, actor)).await?)
}

pub async fn mark_read(app: &App, cx: &Cx, input: MarkRead) -> Result<Membership, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.write(move |tx, out| chat::mark_read(tx, out, me, input)).await?)
}

pub async fn set_notify(app: &App, cx: &Cx, input: SetNotify) -> Result<Membership, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.write(move |tx, out| chat::set_notify(tx, out, me, input)).await?)
}

/// What a line calls it. A direct message has no name.
pub fn called(tx: &Transaction, channel_id: i64) -> store::Result<String> {
    Ok(store::channel(tx, channel_id)?.name.map_or("a direct message".into(), |name| format!("#{name}")))
}
