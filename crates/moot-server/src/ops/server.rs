use moot_api::{ApiError, Nothing, ServerInfo};

use super::Cx;
use crate::passkeys::Site;
use crate::{Server, VERSION, auth, store};

pub async fn info(server: &Server, cx: &Cx, _: Nothing) -> Result<ServerInfo, ApiError> {
    let (needs_setup, people) =
        server.accounts.read(|tx| Ok((!store::has_accounts(tx)?, store::demo_people(tx)?))).await?;
    let open_at = match cx.browser.site {
        Some(_) => None,
        None => server.sites().first().map(Site::address),
    };
    let demo = server.demo.then_some(people);
    Ok(ServerInfo { version: VERSION.into(), needs_setup, open_at, demo, min_password: auth::MIN_PASSWORD })
}
