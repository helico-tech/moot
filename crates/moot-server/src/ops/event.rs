use moot_api::{ApiError, EventPage, ListEvents};

use super::{Cx, invalid};
use crate::App;
use crate::store::{self, Page, events_after, newest_seq};

/// The longest page. Whoever asks for more gets this.
const LONGEST: u32 = 500;

pub async fn list(app: &App, cx: &Cx, input: ListEvents) -> Result<EventPage, ApiError> {
    let me = cx.caller()?.id;
    if input.limit == 0 {
        return Err(invalid("Ask for 1 or more.").at("limit"));
    }
    let limit = input.limit.min(LONGEST);
    let page = app.store.read(move |tx| {
        let found = match input.since {
            Some(since) => events_after(tx, me, since, limit)?,
            None => None,
        };
        let reset = found.is_none() && input.since.is_some();
        let Page { frames, seq, more } = match found {
            Some(page) => page,
            None => Page { frames: Vec::new(), seq: newest_seq(tx)?, more: false },
        };
        let items = frames.iter().map(|(_, text)| serde_json::from_str(text)).collect::<Result<Vec<_>, _>>();
        let items = items.map_err(store::Error::from)?;
        Ok(EventPage { count: items.len() as u32, items, limit, truncated: more, seq, reset })
    });
    Ok(page.await?)
}
