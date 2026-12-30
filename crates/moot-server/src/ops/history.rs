//! Reading, searching and changing messages in a conversation.
use moot_api::{
    ApiError, EditMessage, ErrorCode, EventBody, List, ListMessages, Message, MessagePage, ReactToMessage,
    SearchMessages, SendMessage, Time,
};

use crate::chat::can_write;

use crate::input::{Page, invalid};
use crate::store::{self, Out, Part, Sent, Transaction};
use crate::{mentions, text, time};

/// The boolean is true only for the write that created the message. Retries never notify twice.
pub fn send(
    me: i64,
    input: SendMessage,
    now: Time,
    make: impl FnOnce(&Transaction, &mut Out) -> store::Result<()>,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<(Message, bool)>, ApiError> {
    let text = crate::input::message_text(&input)?;
    Ok(move |tx: &Transaction, out: &mut Out| {
        let (channel, new_dm) = match input.channel.person() {
            Some(person) => crate::chat::direct(tx, out, &[person], me, now)?,
            None => (store::readable(tx, &input.channel, me)?, false),
        };
        // Before the rest: a retry gets the answer that was lost, even after archival.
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
            return Err(crate::attachments::gone().at("file_ids").into());
        }
        // Creation is checked last. A bad nonce, thread or file must still get its own error.
        if new_dm {
            make(tx, out)?;
        }
        store::set_mentions(tx, id, thread, &mentions::named(&text))?;
        let message = store::message(tx, id)?;
        out.events.push(Sent {
            channel_id: Some(channel),
            user_id: None,
            body: EventBody::MessageCreated { message: message.clone(), thread: store::thread_of(tx, &message)? },
        });
        Ok((message, true))
    })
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

pub fn list(tx: &Transaction, me: i64, input: ListMessages) -> store::Result<MessagePage> {
    let part = match (input.before, input.after, input.around) {
        (None, None, None) => Part::Newest,
        (Some(id), None, None) => Part::Before(id),
        (None, Some(id), None) => Part::After(id),
        (None, None, Some(id)) => Part::Around(id),
        _ => return Err(invalid("Use one of before, after and around.").into()),
    };
    let channel = store::readable(tx, &input.channel, me)?;
    let thread = input.thread_id.map(|id| root(tx, channel, id)).transpose()?;
    store::messages(tx, channel, thread, part, input.limit)
}

pub fn show(tx: &Transaction, me: i64, id: i64) -> store::Result<Message> {
    store::message_for(tx, id, me)?.ok_or_else(|| gone().into())
}

/// Parse and validate the query before taking the reader.
pub fn search(
    me: i64,
    input: SearchMessages,
    now: Time,
) -> Result<impl FnOnce(&Transaction) -> store::Result<List<Message>>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    text::query(&input.query).map_err(|e| e.at("query"))?;
    let from = input.from.map(|at| time::moment(&at, now.0)).transpose().map_err(|e| e.at("from"))?;
    let to = input.to.map(|at| time::moment(&at, now.0)).transpose().map_err(|e| e.at("to"))?;
    let words = store::fts_query(&input.query)
        .ok_or_else(|| invalid("Search for at least one letter or number.").at("query"))?;
    Ok(move |tx: &Transaction| {
        let channel = input.channel.map(|channel| store::readable(tx, &channel, me)).transpose()?;
        let author = input.author.map(|who| store::user(tx, &who)).transpose()?.map(|user| user.id);
        // The newest comes first, so the next page is what is before the cursor.
        let before = input.cursor.as_ref().map(|_| page.after);
        let found = store::search(tx, me, &store::Search { words, channel, author, from, to, before }, page.most())?;
        Ok(page.list(found, |message| message.id))
    })
}

pub fn edit(
    me: i64,
    input: EditMessage,
    now: Time,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<Message>, ApiError> {
    let text = text::message(&input.text).map_err(|e| e.at("text"))?;
    Ok(move |tx: &Transaction, out: &mut Out| {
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
    })
}

pub enum Reaction {
    Add(Time),
    Remove,
}

pub fn react(
    me: i64,
    input: ReactToMessage,
    change: Reaction,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<Message>, ApiError> {
    const MOST_EMOJI: usize = 20;
    text::emoji(&input.emoji).map_err(|e| e.at("emoji"))?;
    let emoji = input.emoji;
    Ok(move |tx: &Transaction, out: &mut Out| {
        let old = there(tx, input.message_id, me)?;
        let channel_id = old.channel_id;
        can_write(tx, channel_id, me)?;
        let body = match change {
            Reaction::Add(now) => {
                if old.reactions.len() >= MOST_EMOJI && old.reactions.iter().all(|r| r.emoji != emoji) {
                    let text = format!("A message can have {MOST_EMOJI} different emoji.");
                    return Err(ApiError::new(ErrorCode::Conflict, text).into());
                }
                if !store::add_reaction(tx, old.id, me, &emoji, now)? {
                    return Ok(old);
                }
                EventBody::ReactionAdded { channel_id, message_id: old.id, emoji, user_id: me }
            }
            Reaction::Remove => {
                if !store::remove_reaction(tx, old.id, me, &emoji)? {
                    return Ok(old);
                }
                EventBody::ReactionRemoved { channel_id, message_id: old.id, emoji, user_id: me }
            }
        };
        out.events.push(Sent { channel_id: Some(channel_id), user_id: None, body });
        store::message(tx, old.id)
    })
}

/// A deleted message with replies still shows, but nobody can change it.
pub(super) fn there(tx: &Transaction, id: i64, me: i64) -> store::Result<Message> {
    let message = store::message_for(tx, id, me)?.filter(|message| message.deleted_at.is_none());
    message.ok_or_else(|| gone().into())
}

/// The same words for one that is somewhere else: nobody learns that there is one.
pub(super) fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That message is gone.")
}

/// The message that a thread hangs on. A reply leads to it too.
pub(super) fn root(tx: &Transaction, channel: i64, id: i64) -> store::Result<i64> {
    store::root_of(tx, channel, id)?.ok_or_else(|| gone().into())
}
