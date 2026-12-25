use moot_api::{ApiError, ErrorCode, EventBody, ListMessages, Message, MessagePage, OneMessage, SendMessage};

use super::channel::{is_in, open, seen};
use super::{Cx, invalid};
use crate::store::{self, Part, Sent};
use crate::{App, text};

/// The longest page of messages. Whoever asks for more gets this.
const LONGEST: u32 = 200;

pub async fn send(app: &App, cx: &Cx, input: SendMessage) -> Result<Message, ApiError> {
    let me = cx.caller()?.id;
    let text = text::message(&input.text).map_err(|e| e.at("text"))?;
    input.nonce.as_deref().map_or(Ok(()), text::nonce).map_err(|e| e.at("nonce"))?;
    let now = app.clock.now();
    let message = app.store.write(move |tx, out| {
        let channel = seen(tx, &input.channel, me)?;
        // Before the rest: whoever tries again gets the answer that was lost, also when the channel has been archived since.
        if let Some(nonce) = &input.nonce
            && let Some(first) = store::message_with_nonce(tx, me, nonce)?
        {
            return Ok(first);
        }
        is_in(&channel)?;
        open(&channel)?;
        let id = store::add_message(tx, channel.id, me, &text, input.nonce.as_deref(), now)?;
        let message = store::message(tx, id)?;
        out.events.push(Sent {
            channel_id: Some(channel.id),
            user_id: None,
            body: EventBody::MessageCreated { message: message.clone(), thread: None },
        });
        Ok(message)
    });
    Ok(message.await?)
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
    if input.limit == 0 {
        return Err(invalid("Ask for 1 or more.").at("limit"));
    }
    let page = app.store.read(move |tx| {
        let channel = store::readable(tx, &input.channel, me)?;
        store::messages(tx, channel, part, input.limit.min(LONGEST))
    });
    Ok(page.await?)
}

pub async fn show(app: &App, cx: &Cx, input: OneMessage) -> Result<Message, ApiError> {
    let me = cx.caller()?.id;
    let message = app.store.read(move |tx| store::message_for(tx, input.message_id, me)).await?;
    // The same words for one that is somewhere else: nobody learns that there is one.
    message.ok_or_else(|| ApiError::new(ErrorCode::NotFound, "That message is gone."))
}
