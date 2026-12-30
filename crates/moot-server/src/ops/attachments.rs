//! File transfer limits, visibility and removal. Bytes are retired only after commit.
use crate::identity::Caller;
use crate::input::invalid;
use crate::store::{self, Actor, Out, Sent, Transaction};
use crate::{membership, preview::Asked, text, upload};
use moot_api::{ApiError, DeleteFile, ErrorCode, EventBody, File, Role, Time, UserRef};

/// How many files one person uploads at once. An upload takes as long as its sender likes, and holds two of the files that the
/// server may have open: a service of macOS has 256 of them.
pub const UPLOADS: usize = 10;

/// How many one person downloads at once. More than a browser asks for by itself: that is 6, or as many as there are pictures on
/// the screen when a proxy speaks HTTP/2 with it.
pub const DOWNLOADS: usize = 20;

pub fn too_many_at_once(most: usize) -> ApiError {
    let message = format!("You have {most} files on their way already. Wait until one is there and try again.");
    ApiError { retry_after: Some(10), ..ApiError::new(ErrorCode::RateLimited, message) }
}

/// The same words for one that somebody else has: nobody learns that there is one.
pub fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That file is gone.")
}

pub fn find(tx: &Transaction, me: i64, id: i64) -> store::Result<(File, String)> {
    store::file_for(tx, id, me)?.ok_or_else(|| gone().into())
}

/// A file that somebody can delete, and the sha256 of its bytes.
pub(crate) fn deletable(tx: &Transaction, input: &DeleteFile, caller: &Caller) -> store::Result<(File, String)> {
    let (file, sha256) = find(tx, caller.id, input.file_id)?;
    if file.user_id != caller.id && caller.role == Role::Member {
        return Err(caller.refusal("Only an admin can do this, or the person who uploaded it.").into());
    }
    if store::is_avatar(tx, file.id)? {
        return Err(invalid("This is somebody’s picture. Change it in their profile.").into());
    }
    if input.only_unsent && file.message_id.is_some() {
        return Err(ApiError::new(ErrorCode::Conflict, "This file is on a message now, so it stays.").into());
    }
    Ok((file, sha256))
}

pub fn ask_delete(tx: &Transaction, caller: &Caller, input: DeleteFile) -> store::Result<Asked> {
    let (file, _) = deletable(tx, &input, caller)?;
    let by = store::user(tx, &UserRef::Id(file.user_id))?.handle;
    let place = match file.message_id {
        Some(id) => format!("from @{by} in {}", membership::called(tx, store::message(tx, id)?.channel_id)?),
        None => format!("from @{by}, not sent yet"),
    };
    let line = format!("{}, {}, {place}", text::quoted(&file.name), upload::size(file.size));
    Asked::new(input, Some(vec![line]))
}

pub fn delete(
    tx: &Transaction,
    out: &mut Out,
    input: &DeleteFile,
    caller: &Caller,
    actor: Actor,
    now: Time,
) -> store::Result<String> {
    let (file, sha256) = deletable(tx, input, caller)?;
    store::remove_file(tx, file.id)?;
    // Of one that nobody has sent, nobody has heard.
    let Some(id) = file.message_id else { return Ok(sha256) };
    let left = store::message(tx, id)?;
    out.note(actor.on("file", file.id).of(file.user_id).in_channel(left.channel_id));
    let empty = left.text.is_empty() && left.files.is_empty();
    if empty {
        store::delete_message(tx, id, now)?;
    }
    let message = if empty { store::message(tx, id)? } else { left };
    let (channel_id, thread) = (Some(message.channel_id), store::thread_of(tx, &message)?);
    let body = if empty {
        EventBody::MessageDeleted { message, thread }
    } else {
        EventBody::MessageUpdated { message, thread }
    };
    out.events.push(Sent { channel_id, user_id: None, body });
    Ok(sha256)
}
