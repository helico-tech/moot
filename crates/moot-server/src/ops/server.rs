use moot_api::{ApiError, Nothing, ServerInfo};

use super::Cx;
use crate::{App, VERSION, auth, store};

pub async fn info(app: &App, _: &Cx, _: Nothing) -> Result<ServerInfo, ApiError> {
    let (name, has_users) = app.store.read(|tx| Ok((store::workspace_name(tx)?, store::has_users(tx)?))).await?;
    Ok(ServerInfo { name, version: VERSION.into(), needs_setup: !has_users, min_password: auth::MIN_PASSWORD })
}
