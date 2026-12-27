use moot_api::{ApiError, List, Message, SearchMessages};

use super::{Cx, Page, invalid};
use crate::store::{self, Search};
use crate::{App, text};

/// The longest page. Whoever asks for more gets this.
const LONGEST: u32 = 100;

pub async fn messages(app: &App, cx: &Cx, input: SearchMessages) -> Result<List<Message>, ApiError> {
    let me = cx.caller()?.id;
    let page = Page::of(input.limit.min(LONGEST), input.cursor.as_deref())?;
    text::query(&input.query).map_err(|e| e.at("query"))?;
    let words = store::fts_query(&input.query)
        .ok_or_else(|| invalid("Search for at least one letter or number.").at("query"))?;
    let found = app.store.read(move |tx| {
        let channel = input.channel.map(|channel| store::readable(tx, &channel, me)).transpose()?;
        let author = input.author.map(|who| store::user(tx, &who)).transpose()?.map(|user| user.id);
        // The newest comes first, so the next page is what is before the cursor.
        let before = if input.cursor.is_some() { page.after } else { i64::MAX };
        store::search(tx, me, &Search { words, channel, author, from: input.from, to: input.to, before }, page.most())
    });
    Ok(page.list(found.await?, |message| message.id))
}
