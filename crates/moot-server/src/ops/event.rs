use moot_api::{ApiError, EventPage, ListEvents};

use super::Cx;
use crate::{App, store};

pub async fn list(app: &App, cx: &Cx, input: ListEvents) -> Result<EventPage, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.read(move |tx| store::list_events(tx, me, input)).await?)
}
