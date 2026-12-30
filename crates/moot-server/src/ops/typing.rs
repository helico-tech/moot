use moot_api::{ApiError, Done, OneChat};

use super::Cx;
use crate::{App, chat};

pub async fn start(app: &App, cx: &Cx, input: OneChat) -> Result<Done, ApiError> {
    let me = cx.caller()?.id;
    let (body, others) = app.store.read(move |tx| chat::typing(tx, me, input)).await?;
    app.store.pass(body, Some(others))?;
    Ok(Done {})
}
