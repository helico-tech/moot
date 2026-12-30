use moot_api::{
    ApiError, DeleteMessage, Done, EditMessage, List, ListMessages, Message, MessagePage, OneMessage, ReactToMessage,
    SearchMessages, SendMessage,
};

use super::Cx;
use crate::history::{self, Reaction};
use crate::store::{self, Out, Transaction};
use crate::{App, auth, push, removal};

pub async fn send(app: &App, cx: &Cx, input: SendMessage) -> Result<Message, ApiError> {
    let caller = cx.caller()?.clone();
    let me = caller.id;
    let send = history::send(me, input, app.clock.now(), app.maker(me))?;
    let app = app.clone();
    // Also when whoever wrote it is gone in between: else nobody hears of what they said last.
    let to_the_end = auth::to_the_end(async move {
        let (message, is_new) = app.store.write(send).await?;
        if is_new {
            app.wrote(&caller);
            push::tell(&app, message.id);
        }
        Ok(message)
    });
    to_the_end.await
}

pub async fn list(app: &App, cx: &Cx, input: ListMessages) -> Result<MessagePage, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.read(move |tx| history::list(tx, me, input)).await?)
}

pub async fn show(app: &App, cx: &Cx, input: OneMessage) -> Result<Message, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.read(move |tx| history::show(tx, me, input.message_id)).await?)
}

pub async fn edit(app: &App, cx: &Cx, input: EditMessage) -> Result<Message, ApiError> {
    Ok(app.store.write(history::edit(cx.caller()?.id, input, app.clock.now())?).await?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn delete(app: &App, cx: &Cx, input: DeleteMessage) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        Ok(app.store.read(move |tx| removal::ask_delete(tx, &caller, input, now)).await?)
    }
}

pub async fn delete(app: &App, cx: &Cx, input: DeleteMessage, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let app = app.clone();
    let delete = move |tx: &Transaction, out: &mut Out| removal::delete(tx, out, &input, &caller, actor, now);
    // Also when whoever asks is gone in between: the bytes do not stay behind.
    let to_the_end = auth::to_the_end(async move {
        let files = app.store.write(delete).await?;
        app.files.remove(&app.store, files).await;
        Ok(Done {})
    });
    to_the_end.await
}

pub async fn react(app: &App, cx: &Cx, input: ReactToMessage) -> Result<Message, ApiError> {
    let change = Reaction::Add(app.clock.now());
    Ok(app.store.write(history::react(cx.caller()?.id, input, change)?).await?)
}

pub async fn unreact(app: &App, cx: &Cx, input: ReactToMessage) -> Result<Message, ApiError> {
    Ok(app.store.write(history::react(cx.caller()?.id, input, Reaction::Remove)?).await?)
}

pub async fn search(app: &App, cx: &Cx, input: SearchMessages) -> Result<List<Message>, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.read(history::search(me, input, app.clock.now())?).await?)
}
