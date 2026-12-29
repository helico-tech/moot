use moot_api::{
    ApiError, DeleteMessage, Done, EditMessage, ErrorCode, EventBody, List, ListMessages, Message, MessagePage,
    OneMessage, ReactToMessage, Role, SearchMessages, SendMessage, UserRef,
};

use super::Cx;
use super::channel::can_write;
use crate::auth::Caller;
use crate::history::{self, Reaction, root, there};
use crate::store::{self, Out, Sent, Transaction};
use crate::{App, auth, mentions, push, text, time};

pub async fn send(app: &App, cx: &Cx, input: SendMessage) -> Result<Message, ApiError> {
    let caller = cx.caller()?.clone();
    let me = caller.id;
    let text = crate::input::message_text(&input)?;
    let (room, now) = (app.clone(), app.clock.now());
    let send = move |tx: &Transaction, out: &mut Out| {
        let channel = match input.channel.person() {
            // The first message to somebody makes the place for it. When the message is refused after this, nothing is made.
            Some(person) => super::dm::with(&room, tx, out, &[person], me)?,
            None => store::readable(tx, &input.channel, me)?,
        };
        // Before the rest: whoever tries again gets the answer that was lost, also when the channel has been archived since.
        if let Some(nonce) = &input.nonce
            && let Some(first) = store::message_with_nonce(tx, me, nonce)?
        {
            if is_again(tx, &first, channel, &text, input.thread_id, &input.file_ids)? {
                return Ok((first, false));
            }
            let text = format!("You used this nonce for message {}, and that is another one.", first.id);
            return Err(ApiError::new(ErrorCode::Conflict, text).at("nonce").into());
        }
        can_write(tx, channel, me)?;
        let thread = input.thread_id.map(|id| root(tx, channel, id)).transpose()?;
        let id = store::add_message(tx, channel, me, &text, thread, input.nonce.as_deref(), now)?;
        if !store::attach(tx, id, me, &input.file_ids)? {
            return Err(super::file::gone().at("file_ids").into());
        }
        store::set_mentions(tx, id, thread, &mentions::named(&text))?;
        let message = store::message(tx, id)?;
        out.events.push(Sent {
            channel_id: Some(channel),
            user_id: None,
            body: EventBody::MessageCreated { message: message.clone(), thread: store::thread_of(tx, &message)? },
        });
        Ok((message, true))
    };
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

/// Whether this is the first message once more: contract.md, section 1, "A second try".
fn is_again(
    tx: &Transaction,
    first: &Message,
    channel: i64,
    text: &str,
    thread: Option<i64>,
    files: &[i64],
) -> store::Result<bool> {
    let in_it = match thread {
        Some(id) => first.thread_id.is_some() && store::thread_with(tx, channel, id)? == first.thread_id,
        None => first.thread_id.is_none(),
    };
    if first.channel_id != channel || !in_it {
        return Ok(false);
    }
    if first.edited_at.is_some() || first.deleted_at.is_some() {
        return Ok(true);
    }
    // Somebody can delete one file of it, and that is no edit. So one that is named and not on it has to be gone.
    let has = |id: &i64| first.files.iter().any(|file| file.id == *id);
    for id in files.iter().filter(|id| !has(id)) {
        if store::is_upload_of(tx, *id, first.user_id)? {
            return Ok(false);
        }
    }
    Ok(first.text == text && first.files.iter().all(|file| files.contains(&file.id)))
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
