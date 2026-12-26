use moot_api::{AccountShown, ApiError, List, Me, MyWorkspace, Nothing, Notify};

use super::Cx;
use crate::{App, Server, store};

/// The most workspaces in one answer.
const MOST: u32 = 1000;

pub async fn show(server: &Server, cx: &Cx, _: Nothing) -> Result<AccountShown, ApiError> {
    let me = cx.account()?;
    let id = me.id;
    let (account, places) =
        server.accounts.read(move |tx| Ok((store::account(tx, id)?, store::workspaces_of(tx, id)?))).await?;
    let mut items = Vec::new();
    for app in server.workspaces().into_iter().filter(|app| places.contains(&app.id)) {
        items.extend(mine(&app, me.uid).await?);
    }
    Ok(AccountShown { account, workspaces: by_name(items, |one| (&one.name, one.id)) })
}

/// Workspaces as a list, in the order of their names.
pub fn by_name<T>(mut items: Vec<T>, name: impl Fn(&T) -> (&String, i64)) -> List<T> {
    items.sort_by_cached_key(|one| {
        let (name, id) = name(one);
        (name.to_lowercase(), id)
    });
    let truncated = items.len() > MOST as usize;
    items.truncate(MOST as usize);
    List { count: items.len() as u32, limit: MOST, truncated, next_cursor: None, items }
}

/// A workspace as somebody who is in it sees it from outside: what its sidebar would say. `None` when they are not in it, or
/// not any more.
pub async fn mine(app: &App, uid: store::Uid) -> Result<Option<MyWorkspace>, ApiError> {
    let (id, address) = (app.id, app.address.to_string());
    let mine = app.store.read(move |tx| {
        let Some((user, role)) = store::user_of_account(tx, &uid)? else { return Ok(None) };
        let Me { notify, .. } = store::me(tx, user)?;
        let channels = store::channels_of(tx, user)?.into_iter().filter(|channel| channel.archived_at.is_none());
        let heard = channels.filter_map(|channel| channel.me).filter(|me| me.notify.unwrap_or(notify) != Notify::None);
        let (unread, mentions) =
            heard.fold((false, 0), |(unread, sum), me| (unread || me.unread_count > 0, sum + me.mention_count));
        let name = store::workspace(tx)?.name;
        Ok(Some(MyWorkspace { id, address, name, role, unread, mention_count: mentions.min(100) }))
    });
    Ok(mine.await?)
}
