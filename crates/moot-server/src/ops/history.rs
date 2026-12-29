//! Reading a conversation and searching the conversations somebody can read.
use moot_api::{ApiError, ErrorCode, List, ListMessages, Message, MessagePage, SearchMessages, Time};

use crate::input::{Page, invalid};
use crate::store::{self, Part, Transaction};
use crate::{text, time};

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

/// The same words for one that is somewhere else: nobody learns that there is one.
pub(super) fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That message is gone.")
}

/// The message that a thread hangs on. A reply leads to it too.
pub(super) fn root(tx: &Transaction, channel: i64, id: i64) -> store::Result<i64> {
    store::root_of(tx, channel, id)?.ok_or_else(|| gone().into())
}
