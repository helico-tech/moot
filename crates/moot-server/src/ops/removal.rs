//! Deleting a message requires read access, even for an admin. Archived channels still allow it.
use crate::identity::Caller;
use crate::store::{self, Actor, Out, Sent, Transaction};
use crate::{membership, preview::Asked, text, time};
use moot_api::{ApiError, DeleteMessage, ErrorCode, EventBody, Message, Role, Time, UserRef};
use sha2::{Digest, Sha256};

/// The same words for one that is somewhere else: nobody learns that there is one.
pub fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That message is gone.")
}

/// A message that this person can read, and that nobody has deleted. A deleted one with replies still shows, and is gone.
pub(super) fn there(tx: &Transaction, id: i64, me: i64) -> store::Result<Message> {
    let message = store::message_for(tx, id, me)?.filter(|message| message.deleted_at.is_none());
    message.ok_or_else(|| gone().into())
}

/// A message that somebody can delete.
fn deletable(tx: &Transaction, id: i64, caller: &Caller) -> store::Result<Message> {
    let message = there(tx, id, caller.id)?;
    if message.user_id != caller.id && caller.role == Role::Member {
        return Err(caller.refusal("Only an admin can do this, or the person who wrote it.").into());
    }
    Ok(message)
}

pub fn ask_delete(tx: &Transaction, caller: &Caller, input: DeleteMessage, now: Time) -> store::Result<Asked> {
    let message = deletable(tx, input.message_id, caller)?;
    let by = store::user(tx, &UserRef::Id(message.user_id))?.handle;
    let (place, day) = (membership::called(tx, message.channel_id)?, time::day(message.created_at, now));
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
    // The displayed year can change between turns. Compare the original target instead,
    // including edits beyond the short quote, without sending the whole text to Server.
    let mut fixed = vec![
        by,
        place,
        message.user_id.to_string(),
        message.channel_id.to_string(),
        message.created_at.0.to_string(),
        crate::upload::digest(&Sha256::digest(message.text)),
    ];
    fixed.extend(message.files.iter().map(|file| file.id.to_string()));
    Ok(Asked::new(input, Some(lines))?.fixed(fixed))
}

/// The host retires the removed digests, never the objects of files still in use.
pub fn delete(
    tx: &Transaction,
    out: &mut Out,
    input: &DeleteMessage,
    caller: &Caller,
    actor: Actor,
    now: Time,
) -> store::Result<Vec<String>> {
    let old = deletable(tx, input.message_id, caller)?;
    let files = store::delete_message(tx, old.id, now)?;
    out.note(actor.on("message", old.id).of(old.user_id).in_channel(old.channel_id));
    let message = store::message(tx, old.id)?;
    out.events.push(Sent {
        channel_id: Some(message.channel_id),
        user_id: None,
        body: EventBody::MessageDeleted { thread: store::thread_of(tx, &message)?, message },
    });
    Ok(files)
}
