use moot_api::{ApiError, Boot, Nothing};

use super::Cx;
use crate::{App, VERSION, store};

/// The most characters in a message.
const MAX_MESSAGE: u32 = 8_000;
/// The most bytes in a file.
const MAX_UPLOAD: u64 = 50_000_000;

pub async fn boot(app: &App, cx: &Cx, _: Nothing) -> Result<Boot, ApiError> {
    let me = cx.caller()?.id;
    // In one transaction: whatever is not in here has a later `seq`, and comes on the stream.
    let boot = app.store.read(move |tx| {
        Ok(Boot {
            me: store::me(tx, me)?,
            workspace: store::workspace(tx)?,
            users: store::users(tx, 0, u32::MAX)?,
            channels: store::channels_of(tx, me)?,
            active_user_ids: Vec::new(), // nobody tells yet whether they are there
            seq: store::newest_seq(tx)?,
            version: VERSION.into(),
            max_message: MAX_MESSAGE,
            max_upload: MAX_UPLOAD,
        })
    });
    Ok(boot.await?)
}
