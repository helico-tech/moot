use moot_api::{ApiError, ErrorCode, File, OneFile};

use super::Cx;
use crate::{App, store};

pub async fn show(app: &App, cx: &Cx, input: OneFile) -> Result<File, ApiError> {
    Ok(find(app, cx.caller()?.id, input.file_id).await?.0)
}

/// A file that this person may read, and the sha256 of its bytes. The download asks here too.
pub async fn find(app: &App, me: i64, id: i64) -> Result<(File, String), ApiError> {
    app.store.read(move |tx| store::file_for(tx, id, me)).await?.ok_or_else(gone)
}

/// The same words for one that somebody else has: nobody learns that there is one.
pub fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That file is gone.")
}
