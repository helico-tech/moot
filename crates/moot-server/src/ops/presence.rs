use moot_api::{ApiError, ErrorCode, Nothing, Presence, SetPresence, UserKind, UserRef};

use super::Cx;
use crate::{App, store};

pub async fn set(app: &App, cx: &Cx, input: SetPresence) -> Result<Nothing, ApiError> {
    let me = cx.caller()?.id;
    let user = app.store.read(move |tx| store::user(tx, &UserRef::Id(me))).await?;
    if user.kind == UserKind::Bot {
        return Err(ApiError::new(ErrorCode::Forbidden, "Only a person can do this."));
    }
    app.streams.say(me, (input.state == Presence::Active).then(|| app.clock.now()));
    app.active();
    Ok(Nothing {})
}
