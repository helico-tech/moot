use moot_api::{ApiError, Done, Presence, SetPresence};

use super::Cx;
use crate::App;

pub async fn set(app: &App, cx: &Cx, input: SetPresence) -> Result<Done, ApiError> {
    let who = cx.caller()?;
    super::people_only(app, who.id).await?;
    app.streams.say(who, (input.state == Presence::Active).then(|| app.clock.now()));
    app.active();
    Ok(Done {})
}
