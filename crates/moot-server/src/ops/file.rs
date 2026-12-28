use base64::Engine;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD};
use moot_api::{
    ApiError, DeleteFile, Done, DownloadFile, ErrorCode, EventBody, File, FileDownload, FileUpload, Limit, OneFile,
    Role, UploadFile, UserRef,
};

use super::{Cx, invalid};
use crate::addresses::Coming;
use crate::auth::Caller;
use crate::store::{self, Out, Sent, Transaction};
use crate::{App, auth, files, text};

/// The most bytes in `content`: with that a call is still below the most of a request.
const CONTENT: usize = 180_000;
/// The pictures that an agent can look at, and the most bytes of one.
pub const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
const PICTURE: u64 = 1_000_000;
/// The most characters of anything else in an answer. With the rest of it that is below the 50,000 of [`crate::mcp`].
const TEXT: usize = 40_000;

pub async fn show(app: &App, cx: &Cx, input: OneFile) -> Result<File, ApiError> {
    Ok(find(app, cx.caller()?.id, input.file_id).await?.0)
}

/// Where files are, for whoever has no key at hand: a whole address, without a slash at the end.
fn here(app: &App, cx: &Cx) -> String {
    let server = cx.browser.address.clone().unwrap_or_else(|| app.open_url());
    format!("{server}/{}", app.address)
}

pub async fn upload(app: &App, cx: &Cx, input: UploadFile) -> Result<FileUpload, ApiError> {
    let me = cx.caller()?.id;
    let UploadFile { name, content, r#type, width, height } = input;
    let (said, shown) = (r#type.as_deref().and_then(files::said), width.zip(height));
    let Some(content) = content else {
        let coming = Coming { name: text::file_name(&name), said, shown };
        let (key, until) = app.files.addresses.for_upload(&cx.asks, coming, app.clock.now())?;
        let upload_url = format!("{}/api/v1/files?key={key}", here(app, cx));
        return Ok(FileUpload { file: None, upload_url: Some(upload_url), expires_at: Some(until) });
    };
    if app.limits {
        app.buckets.check(cx, Limit::Uploads)?;
    }
    let bytes = decoded(&content).map_err(|e| e.at("content"))?;
    let app = app.clone();
    let kept = auth::to_the_end(async move { files::add(&app, me, &name, &bytes, said.as_deref(), shown).await });
    let file = kept.await.map_err(|e| if e.code == ErrorCode::Invalid { e.at("content") } else { e })?;
    Ok(FileUpload { file: Some(file), upload_url: None, expires_at: None })
}

/// The bytes in `content`. Many programs break base64 into lines, and some leave out the `=` at its end.
fn decoded(content: &str) -> Result<Vec<u8>, ApiError> {
    const EITHER: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let content: Vec<u8> = content.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let bytes = EITHER.decode(content).map_err(|_| invalid("This is not base64."))?;
    if bytes.len() > CONTENT {
        let text = "content takes a file of up to 180 KB. Leave it out, and send the bytes to the upload_url.";
        return Err(ApiError::new(ErrorCode::TooLarge, text));
    }
    Ok(bytes)
}

pub async fn download(app: &App, cx: &Cx, input: DownloadFile) -> Result<FileDownload, ApiError> {
    let me = cx.caller()?.id;
    let (file, sha256) = find(app, me, input.file_id).await?;
    let content = if input.inline { Some(inline(app, &file, &sha256).await?) } else { None };
    let (key, expires_at) = app.files.addresses.for_download(&cx.asks, file.id, app.clock.now())?;
    let name = text::percent_encoded(&file.name);
    let download_url = format!("{}/files/{}/{name}?key={key}", here(app, cx), file.id);
    let (content, content_is_base64) = content.map_or((None, false), |(content, is)| (Some(content), is));
    Ok(FileDownload { file, download_url, expires_at, content, content_is_base64 })
}

/// A file as it stands in an answer, and whether that is base64.
async fn inline(app: &App, file: &File, sha256: &str) -> Result<(String, bool), ApiError> {
    let too_big = || invalid("This file is too big for that. Use the download_url.").at("inline");
    let is_picture = PICTURES.contains(&file.r#type.as_str());
    // A character has up to 4 bytes.
    if file.size > if is_picture { PICTURE } else { 4 * TEXT as u64 } {
        return Err(too_big());
    }
    let bytes = app.files.whole(sha256, file.size).await?;
    if is_picture {
        return Ok((STANDARD.encode(bytes), true));
    }
    let is_plain = |text: &&str| !text.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r'));
    let (content, is_base64) = match std::str::from_utf8(&bytes).ok().filter(is_plain) {
        Some(text) => (text.to_string(), false),
        None => (STANDARD.encode(bytes), true),
    };
    // As JavaScript counts them, because that is what counts the answer: an emoji is two.
    if content.encode_utf16().count() > TEXT { Err(too_big()) } else { Ok((content, is_base64)) }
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

pub async fn delete(app: &App, cx: &Cx, input: DeleteFile, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let app = app.clone();
    let delete = move |tx: &Transaction, out: &mut Out| {
        let (file, sha256) = deletable(tx, &input, &caller)?;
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
