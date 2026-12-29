use moot_api::{
    ApiError, DeleteFile, Done, DownloadFile, ErrorCode, File, FileDownload, FileUpload, Limit, OneFile, UploadFile,
    UserRef,
};

use super::Cx;
pub use crate::attachments::gone;
pub use crate::download::PICTURES;
use crate::store::{self, Out, Transaction};
use crate::{App, attachments, auth, download, files, text, upload};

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
    let (coming, content) = upload::split(input);
    let Some(content) = content else {
        let (key, until) = app.files.addresses.for_upload((app.id, me), &cx.asks, coming, app.clock.now())?;
        let upload_url = format!("{}/api/v1/files?key={key}", here(app, cx));
        return Ok(FileUpload { file: None, upload_url: Some(upload_url), expires_at: Some(until) });
    };
    if app.limits {
        app.buckets.check(cx, Limit::Uploads)?;
    }
    let bytes = upload::decoded(&content)?;
    let app = app.clone();
    let kept = auth::to_the_end(async move { files::add_bytes(&app, me, coming, &bytes).await });
    let file = kept.await.map_err(|e| if e.code == ErrorCode::Invalid { e.at("content") } else { e })?;
    Ok(upload::uploaded(file))
}

pub async fn download(app: &App, cx: &Cx, input: DownloadFile) -> Result<FileDownload, ApiError> {
    let me = cx.caller()?.id;
    let (file, sha256) = find(app, me, input.file_id).await?;
    let content = if input.inline {
        download::check_inline(&file)?;
        let bytes = app.files.whole(&sha256, &file).await?;
        Some(download::inline(&file, &bytes)?)
    } else {
        None
    };
    let address = app.files.addresses.for_download((app.id, me), &cx.asks, file.id, app.clock.now())?;
    Ok(download::answer(&here(app, cx), file, address, content))
}

pub mod asks {
    use super::*;
    use crate::ops::channel::called;
    use crate::ops::question::Asked;
    pub async fn delete(app: &App, cx: &Cx, input: DeleteFile) -> Result<Asked, ApiError> {
        let caller = cx.caller()?.clone();
        let asked = app.store.read(move |tx| {
            let (file, _) = attachments::deletable(tx, &input, &caller)?;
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
    let delete = move |tx: &Transaction, out: &mut Out| attachments::delete(tx, out, &input, &caller, actor, now);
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
    Ok(app.store.read(move |tx| attachments::find(tx, me, id)).await?)
}
