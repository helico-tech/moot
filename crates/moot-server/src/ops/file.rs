use moot_api::{ApiError, DeleteFile, Done, ErrorCode, EventBody, File, OneFile, Role, UserRef};

use super::{Cx, invalid};
use crate::auth::Caller;
use crate::store::{self, Out, Sent, Transaction};
use crate::{App, auth};

pub async fn show(app: &App, cx: &Cx, input: OneFile) -> Result<File, ApiError> {
    Ok(find(app, cx.caller()?.id, input.file_id).await?.0)
}

/// A file that somebody can delete, and the sha256 of its bytes.
fn deletable(tx: &Transaction, input: &DeleteFile, caller: &Caller) -> store::Result<(File, String)> {
    let (file, sha256) = store::file_for(tx, input.file_id, caller.id)?.ok_or_else(gone)?;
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

pub mod asks {
    use super::*;
    use crate::ops::channel::called;
    use crate::ops::question::Asked;
    use crate::{files, text};

    pub async fn delete(app: &App, cx: &Cx, input: DeleteFile) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        let asked = app.store.read(move |tx| {
            let (file, _) = deletable(tx, &input, &caller)?;
            let by = store::user(tx, &UserRef::Id(file.user_id))?.handle;
            let place = match file.message_id {
                Some(id) => format!("from @{by} in {}", called(tx, store::message(tx, id)?.channel_id)?),
                None => format!("from @{by}, not sent yet"),
            };
            let line = format!("{}, {}, {place}", text::quoted(&file.name), files::size(file.size));
            Asked::new(input, Some(vec![line]))
        });
        Ok(asked.await?)
    }
}

pub async fn delete(app: &App, cx: &Cx, input: DeleteFile) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let app = app.clone();
    let delete = move |tx: &Transaction, out: &mut Out| {
        let (file, sha256) = deletable(tx, &input, &caller)?;
        store::remove_file(tx, file.id)?;
        // Of one that nobody has sent, nobody has heard.
        let Some(id) = file.message_id else { return Ok(sha256) };
        let left = store::message(tx, id)?;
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
    };
    // Also when whoever asks is gone in between: the bytes do not stay behind.
    let to_the_end = auth::to_the_end(async move {
        let sha256 = app.store.write(delete).await?;
        app.files.remove(&app.store, vec![sha256]).await;
        Ok(Done {})
    });
    to_the_end.await
}

/// A file that this person may read, and the sha256 of its bytes. The download asks here too.
pub async fn find(app: &App, me: i64, id: i64) -> Result<(File, String), ApiError> {
    app.store.read(move |tx| store::file_for(tx, id, me)).await?.ok_or_else(gone)
}

/// The same words for one that somebody else has: nobody learns that there is one.
pub fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That file is gone.")
}
