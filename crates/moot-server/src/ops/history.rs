//! The channel-only message.send path for the local incoming webhook checks.
use crate::chat::can_write;
use crate::mentions;
use crate::store::{self, Out, Sent, Transaction};
use moot_api::{ApiError, ErrorCode, EventBody, Message, SendMessage, Time};

/// The boolean is true only for the write that created the message. Retries never notify twice.
pub fn send(
    me: i64,
    input: SendMessage,
    now: Time,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<(Message, bool)>, ApiError> {
    // A hook can never open a DM, reply to a thread or attach somebody's file.
    if !matches!(input.channel, moot_api::ChannelRef::Id(_)) || input.thread_id.is_some() || !input.file_ids.is_empty()
    {
        return Err(crate::input::invalid("Only a message in the webhook’s channel is allowed."));
    }
    let text = crate::input::message_text(&input)?;
    Ok(move |tx: &Transaction, out: &mut Out| {
        let channel = store::readable(tx, &input.channel, me)?;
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

/// The same words for one that is somewhere else: nobody learns that there is one.
pub(super) fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That message is gone.")
}

/// The message that a thread hangs on. A reply leads to it too.
pub(super) fn root(tx: &Transaction, channel: i64, id: i64) -> store::Result<i64> {
    store::root_of(tx, channel, id)?.ok_or_else(|| gone().into())
}
