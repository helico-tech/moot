use moot_api::{ApiError, Channel, OpenDm};

use super::Cx;
use crate::{App, chat};

pub async fn open(app: &App, cx: &Cx, input: OpenDm) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.write(chat::open_dm(me, input, app.clock.now(), app.maker(me))?).await?)
}
