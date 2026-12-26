use moot_api::{ApiError, Nothing, ServerInfo};

use super::Cx;
use crate::{Server, VERSION, auth, store};

pub async fn info(server: &Server, _: &Cx, _: Nothing) -> Result<ServerInfo, ApiError> {
    let needs_setup = !server.accounts.read(store::has_accounts).await?;
    Ok(ServerInfo { version: VERSION.into(), needs_setup, min_password: auth::MIN_PASSWORD })
}
