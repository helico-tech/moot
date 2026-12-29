//! Reading, searching and changing messages in a conversation.
use moot_api::{
    ApiError, EditMessage, ErrorCode, EventBody, List, ListMessages, Message, MessagePage, ReactToMessage,
    SearchMessages, Time,
};

use crate::chat::can_write;

use crate::input::{Page, invalid};
use crate::store::{self, Out, Part, Sent, Transaction};
use crate::{mentions, text, time};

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
