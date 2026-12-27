use moot_api::{ApiError, DemoPerson, Nothing, ServerInfo};

use super::Cx;
use crate::passkeys::Site;
use crate::{Server, VERSION, store};

pub async fn info(server: &Server, cx: &Cx, _: Nothing) -> Result<ServerInfo, ApiError> {
    let needs_setup = server.accounts.read(|tx| Ok(!store::has_accounts(tx)?)).await?;
    let open_url = match cx.browser.site {
        Some(_) => None,
        None => server.sites().first().map(Site::address),
    };
    let provider = server.provider.as_ref().map(|one| one.name().to_string());
    let demo = if server.demo { Some(people(server).await?) } else { None };
    Ok(ServerInfo { version: VERSION.into(), needs_setup, open_url, provider, demo })
}

/// Each once, with their role in the oldest of their workspaces.
async fn people(server: &Server) -> Result<Vec<DemoPerson>, ApiError> {
    let mut apps = server.workspaces();
    apps.sort_by_key(|app| app.id);
    let mut all: Vec<DemoPerson> = Vec::new();
    for app in apps {
        for person in app.store.read(store::demo_people).await? {
            if all.iter().all(|one| one.handle != person.handle) {
                all.push(person);
            }
        }
    }
    Ok(all)
}
