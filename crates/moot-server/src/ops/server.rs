use moot_api::{Action, ApiError, DemoPerson, List, ListActions, Nothing, ServerInfo};

use super::Cx;
pub use super::diagnostics::{list_problems, set_log};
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

pub async fn check(server: &Server, cx: &Cx, _: Nothing) -> Result<moot_api::ServerCheck, ApiError> {
    let (me, clock) = (cx.account()?.clone(), server.clock.clone());
    server.accounts.read(move |tx| super::account::still_admin(tx, &me, clock.now())).await?;
    crate::health::check(server).await
}

pub async fn list_actions(server: &Server, cx: &Cx, input: ListActions) -> Result<List<Action>, ApiError> {
    let (me, clock) = (cx.account()?.clone(), server.clock.clone());
    let page = super::Page::of(input.limit, input.cursor.as_deref())?;
    let items = server
        .accounts
        .read(move |tx| {
            let now = clock.now();
            super::account::still_admin(tx, &me, now)?;
            store::actions(tx, None, input.user, page.after, page.most(), now)
        })
        .await?;
    Ok(page.list(items, |one| one.id))
}
