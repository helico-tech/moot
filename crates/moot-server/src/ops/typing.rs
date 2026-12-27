use moot_api::{ApiError, EventBody, Nothing, OneChannel};

use super::Cx;
use super::channel::can_write;
use crate::{App, store};

pub async fn start(app: &App, cx: &Cx, input: OneChannel) -> Result<Nothing, ApiError> {
    let me = cx.caller()?.id;
    let others = app.store.read(move |tx| {
        let channel = store::readable(tx, &input.channel, me)?;
        can_write(tx, channel, me)?;
        let others = store::members(tx, channel, 0, u32::MAX)?.into_iter().map(|one| one.user_id);
        Ok((channel, others.filter(|id| *id != me).collect()))
    });
    let (channel_id, others) = others.await?;
    app.store.pass(EventBody::Typing { channel_id, user_id: me }, Some(others))?;
    Ok(Nothing {})
}
