use moot_api::{
    ApiError, DeleteMessage, Done, EditMessage, ErrorCode, EventBody, List, ListMessages, Message, MessagePage,
    OneMessage, ReactToMessage, Role, SearchMessages, SendMessage, UserRef,
};

use super::channel::can_write;
use super::{Cx, Page, invalid};
use crate::auth::Caller;
use crate::store::{self, Out, Part, Sent, Transaction};
use crate::{App, auth, mentions, push, text, time};

/// How many different ones a message can have.
const MOST_EMOJI: usize = 20;
const MOST_FILES: usize = 10;

pub async fn send(app: &App, cx: &Cx, input: SendMessage) -> Result<Message, ApiError> {
    let caller = cx.caller()?.clone();
    let me = caller.id;
    let text = text::message(&input.text).map_err(|e| e.at("text"))?;
    if text.is_empty() && input.file_ids.is_empty() {
        return Err(invalid("Write something first.").at("text"));
    }
    if input.file_ids.len() > MOST_FILES {
        return Err(invalid(format!("You can add {MOST_FILES} files at a time.")).at("file_ids"));
    }
    input.nonce.as_deref().map_or(Ok(()), text::nonce).map_err(|e| e.at("nonce"))?;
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
    let part = match (input.before, input.after, input.around) {
        (None, None, None) => Part::Newest,
        (Some(id), None, None) => Part::Before(id),
        (None, Some(id), None) => Part::After(id),
        (None, None, Some(id)) => Part::Around(id),
        _ => return Err(invalid("Use one of before, after and around.")),
    };
    let page = app.store.read(move |tx| {
        let channel = store::readable(tx, &input.channel, me)?;
        let thread = input.thread_id.map(|id| root(tx, channel, id)).transpose()?;
        store::messages(tx, channel, thread, part, input.limit)
    });
    Ok(page.await?)
}

pub async fn show(app: &App, cx: &Cx, input: OneMessage) -> Result<Message, ApiError> {
    let me = cx.caller()?.id;
    let message = app.store.read(move |tx| store::message_for(tx, input.message_id, me)).await?;
    message.ok_or_else(gone)
}

pub async fn edit(app: &App, cx: &Cx, input: EditMessage) -> Result<Message, ApiError> {
    let me = cx.caller()?.id;
    let text = text::message(&input.text).map_err(|e| e.at("text"))?;
    let now = app.clock.now();
    let message = app.store.write(move |tx, out| {
        let old = there(tx, input.message_id, me)?;
        if old.user_id != me {
            return Err(ApiError::new(ErrorCode::Forbidden, "Only the person who wrote it can do this.").into());
        }
        can_write(tx, old.channel_id, me)?;
        if text.is_empty() && old.files.is_empty() {
            return Err(invalid("Delete the message instead.").at("text").into());
        }
        if old.text == text {
            return Ok(old);
        }
        store::edit_message(tx, old.id, &text, now)?;
        store::set_mentions(tx, old.id, old.thread_id, &mentions::named(&text))?;
        let message = store::message(tx, old.id)?;
        out.events.push(Sent {
            channel_id: Some(message.channel_id),
            user_id: None,
            body: EventBody::MessageUpdated { message: message.clone(), thread: store::thread_of(tx, &message)? },
        });
        Ok(message)
    });
    Ok(message.await?)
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
    let me = cx.caller()?.id;
    text::emoji(&input.emoji).map_err(|e| e.at("emoji"))?;
    let (emoji, now) = (input.emoji, app.clock.now());
    let message = app.store.write(move |tx, out| {
        let old = there(tx, input.message_id, me)?;
        can_write(tx, old.channel_id, me)?;
        if old.reactions.len() >= MOST_EMOJI && old.reactions.iter().all(|r| r.emoji != emoji) {
            let text = format!("A message can have {MOST_EMOJI} different emoji.");
            return Err(ApiError::new(ErrorCode::Conflict, text).into());
        }
        if !store::add_reaction(tx, old.id, me, &emoji, now)? {
            return Ok(old);
        }
        let body = EventBody::ReactionAdded { channel_id: old.channel_id, message_id: old.id, emoji, user_id: me };
        out.events.push(Sent { channel_id: Some(old.channel_id), user_id: None, body });
        store::message(tx, old.id)
    });
    Ok(message.await?)
}

pub async fn unreact(app: &App, cx: &Cx, input: ReactToMessage) -> Result<Message, ApiError> {
    let me = cx.caller()?.id;
    text::emoji(&input.emoji).map_err(|e| e.at("emoji"))?;
    let emoji = input.emoji;
    let message = app.store.write(move |tx, out| {
        let old = there(tx, input.message_id, me)?;
        can_write(tx, old.channel_id, me)?;
        if !store::remove_reaction(tx, old.id, me, &emoji)? {
            return Ok(old);
        }
        let body = EventBody::ReactionRemoved { channel_id: old.channel_id, message_id: old.id, emoji, user_id: me };
        out.events.push(Sent { channel_id: Some(old.channel_id), user_id: None, body });
        store::message(tx, old.id)
    });
    Ok(message.await?)
}

pub async fn search(app: &App, cx: &Cx, input: SearchMessages) -> Result<List<Message>, ApiError> {
    let me = cx.caller()?.id;
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    text::query(&input.query).map_err(|e| e.at("query"))?;
    let now = app.clock.now().0;
    let from = input.from.map(|at| time::moment(&at, now)).transpose().map_err(|e| e.at("from"))?;
    let to = input.to.map(|at| time::moment(&at, now)).transpose().map_err(|e| e.at("to"))?;
    let words = store::fts_query(&input.query)
        .ok_or_else(|| invalid("Search for at least one letter or number.").at("query"))?;
    let found = app.store.read(move |tx| {
        let channel = input.channel.map(|channel| store::readable(tx, &channel, me)).transpose()?;
        let author = input.author.map(|who| store::user(tx, &who)).transpose()?.map(|user| user.id);
        // The newest comes first, so the next page is what is before the cursor.
        let before = if input.cursor.is_some() { page.after } else { i64::MAX };
        store::search(tx, me, &store::Search { words, channel, author, from, to, before }, page.most())
    });
    Ok(page.list(found.await?, |message| message.id))
}

/// The same words for one that is somewhere else: nobody learns that there is one.
fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That message is gone.")
}

/// The message that a thread hangs on. A reply leads to it too.
fn root(tx: &Transaction, channel: i64, id: i64) -> store::Result<i64> {
    store::root_of(tx, channel, id)?.ok_or_else(|| gone().into())
}

/// A message that this person can read, and that nobody has deleted. A deleted one with replies still shows, and is gone.
fn there(tx: &Transaction, id: i64, me: i64) -> store::Result<Message> {
    let message = store::message_for(tx, id, me)?.filter(|message| message.deleted_at.is_none());
    message.ok_or_else(|| gone().into())
}
