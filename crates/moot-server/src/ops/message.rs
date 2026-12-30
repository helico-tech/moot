use moot_api::{
    ApiError, DeleteMessage, Done, EditMessage, EventBody, List, ListMessages, Message, MessagePage, OneMessage,
    ReactToMessage, Role, SearchMessages, SendMessage, UserRef,
};

use super::Cx;
use crate::auth::Caller;
use crate::history::{self, Reaction, there};
use crate::store::{self, Out, Sent, Transaction};
use crate::{App, auth, push, text, time};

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

/// A message that somebody can delete.
fn deletable(tx: &Transaction, id: i64, caller: &Caller) -> store::Result<Message> {
    let message = there(tx, id, caller.id)?;
    if message.user_id != caller.id && caller.role == Role::Member {
        return Err(caller.refusal("Only an admin can do this, or the person who wrote it.").into());
    }
    Ok(message)
}

pub mod asks {
    use super::*;
    use crate::ops::channel::called;
    use crate::ops::question::Asked;

    pub async fn delete(app: &App, cx: &Cx, input: DeleteMessage) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let asked = app.store.read(move |tx| {
            let message = deletable(tx, input.message_id, &caller)?;
            let by = store::user(tx, &UserRef::Id(message.user_id))?.handle;
            let (place, day) = (called(tx, message.channel_id)?, time::day(message.created_at, now));
            let files = match message.files.len() {
                0 => None,
                1 => Some("1 file".into()),
                n => Some(format!("{n} files")),
            };
            let line = format!("@{by} in {place}, {day}");
            let lines = match (message.text.is_empty(), files) {
                (true, files) => vec![format!("{line}: {}", files.unwrap_or_default())],
                (false, None) => vec![format!("{line}: {}", text::quoted(&message.text))],
                (false, Some(files)) => {
                    vec![format!("{line}: {}", text::quoted(&message.text)), format!("and {files}")]
                }
            };
            Asked::new(input, Some(lines))
        });
        Ok(asked.await?)
    }
}

pub async fn delete(app: &App, cx: &Cx, input: DeleteMessage, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let app = app.clone();
    let delete = move |tx: &Transaction, out: &mut Out| {
        let old = deletable(tx, input.message_id, &caller)?;
        let files = store::delete_message(tx, old.id, now)?;
        out.note(actor.on("message", old.id).of(old.user_id).in_channel(old.channel_id));
        let message = store::message(tx, old.id)?;
        out.events.push(Sent {
            channel_id: Some(message.channel_id),
            user_id: None,
            body: EventBody::MessageDeleted { thread: store::thread_of(tx, &message)?, message },
        });
        Ok(files)
    };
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
