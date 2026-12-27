use std::sync::Arc;

use moot_api::{
    Account, AccountShown, ApiError, ErrorCode, Level, List, ListAccounts, MakeSignInLink, Me, MyWorkspace, Nothing,
    Notify, ServerAccount, SetServerAdmin, SignInLink, Time, UpdateAccount,
};

use super::{Cx, Page};
use crate::auth::SignedIn;
use crate::folder::settle;
use crate::{App, Server, auth, log, store, text};

/// The most workspaces in one answer.
const MOST: u32 = 1000;

pub async fn show(server: &Server, cx: &Cx, _: Nothing) -> Result<AccountShown, ApiError> {
    let me = cx.account()?;
    let id = me.id;
    let issuer = server.provider.as_ref().map(|one| one.issuer());
    let (account, places, connected) = server
        .accounts
        .read(move |tx| {
            let connected = issuer.is_some() && store::connected_to(tx, id)? == issuer;
            Ok((store::account(tx, id)?, store::workspaces_of(tx, id)?, connected))
        })
        .await?;
    let mut items = Vec::new();
    for app in server.workspaces().into_iter().filter(|app| places.contains(&app.id)) {
        items.extend(mine(&app, me.uid).await?);
    }
    Ok(AccountShown { account, connected, workspaces: by_name(items, |one| (&one.name, one.id)).items })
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

/// Writes it in the server's database, and then in each workspace: contract.md, section 2, "When a write needs both databases".
pub async fn update(server: &Server, cx: &Cx, input: UpdateAccount) -> Result<Account, ApiError> {
    let (me, server) = (cx.account()?.clone(), server.clone());
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    auth::to_the_end(async move {
        let _turn = server.turn.clone().lock_owned().await;
        let now = server.clock.now();
        let written = server.accounts.write(move |tx, _| {
            auth::still_there(tx, &me, now)?;
            match store::account_with(tx, &handle)? {
                None => store::set_handle(tx, me.id, &handle)?,
                Some(id) if id == me.id => {}
                Some(_) => {
                    return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
                }
            }
            Ok((store::account(tx, me.id)?, store::handles(tx)?))
        });
        let (account, handles) = written.await?;
        let handles = Arc::new(handles);
        server.step().await;
        // Also when it is the one they had: then it puts right what an earlier one left. Where they are not, nothing changes.
        for app in server.workspaces() {
            let handles = handles.clone();
            // The next start does it again, so nothing has failed for whoever asked.
            if let Err(e) = app.store.write(move |tx, out| settle(tx, out, &handles, None)).await {
                log(format_args!("@{} still has the old handle in /{}: {e}", account.handle, app.address));
            }
            server.step().await;
        }
        Ok(account)
    })
    .await
}

pub async fn list(server: &Server, _: &Cx, input: ListAccounts) -> Result<List<ServerAccount>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let all = server.accounts.read(move |tx| store::all_accounts(tx, page.after, page.most())).await?;
    Ok(page.list(all, |one| one.id))
}

pub async fn set_admin(server: &Server, cx: &Cx, input: SetServerAdmin) -> Result<Account, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let server_admin = input.server_admin;
    let written = server.accounts.write(move |tx, _| {
        let (by, before) = who_becomes_admin(tx, &me, &input, now)?;
        if before.server_admin == server_admin {
            return Ok((before, None));
        }
        if !server_admin {
            // They may have made one for anybody, and could come back with it.
            store::remove_sign_in_links(tx)?;
        }
        store::set_server_admin(tx, before.id, server_admin)?;
        Ok((store::account(tx, before.id)?, Some(by.handle)))
    });
    let (account, by) = written.await?;
    if let Some(by) = by {
        let does = if server_admin { "made" } else { "took server admin away from" };
        let what = if server_admin { " a server admin" } else { "" };
        log(format_args!("@{by} {does} @{}{what}", account.handle));
    }
    Ok(account)
}

/// Who asks for it, and whom it is about as they are now.
fn who_becomes_admin(
    tx: &store::Transaction,
    me: &SignedIn,
    input: &SetServerAdmin,
    now: Time,
) -> store::Result<(Account, Account)> {
    let by = still_admin(tx, me, now)?;
    let account = store::account(tx, with_handle(tx, &input.account)?)?;
    if account.server_admin && !input.server_admin && store::is_last_server_admin(tx, account.id)? {
        return Err(ApiError::new(ErrorCode::Conflict, "Make someone else a server admin first.").into());
    }
    Ok((by, account))
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn set_admin(server: &Server, cx: &Cx, input: SetServerAdmin) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        let asked = server.accounts.read(move |tx| {
            let (_, of) = who_becomes_admin(tx, &me, &input, now)?;
            let input = SetServerAdmin { account: of.handle.clone(), ..input };
            if of.server_admin == input.server_admin {
                return Asked::already(input, of);
            }
            let what = if input.server_admin { "a server admin from now on" } else { "no server admin any more" };
            let line = format!("@{}, {}: {what}", of.handle, text::quoted(&of.name));
            // The account too: a handle can be somebody else's tomorrow, who is called the same.
            Ok(Asked::new(input, Some(vec![line.clone()]))?.fixed(vec![line, of.id.to_string()]))
        });
        Ok(asked.await?)
    }

    pub async fn sign_in_link(server: &Server, cx: &Cx, input: MakeSignInLink) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        let asked = server.accounts.read(move |tx| {
            let (_, of) = whose_link(tx, &me, input.account.as_deref(), now)?;
            let line = format!("@{0}. Whoever opens the link is @{0}.", of.handle);
            let input = MakeSignInLink { account: Some(of.handle), ..input };
            Ok(Asked::new(input, Some(vec![line.clone()]))?.fixed(vec![line, of.id.to_string()]))
        });
        Ok(asked.await?)
    }
}

/// Who asks for it, and whom it signs in.
fn whose_link(
    tx: &store::Transaction,
    me: &SignedIn,
    typed: Option<&str>,
    now: Time,
) -> store::Result<(Account, Account)> {
    auth::still_there(tx, me, now)?;
    let by = store::account(tx, me.id)?;
    let Some(typed) = typed.filter(|typed| text::handle(typed).ok().as_ref() != Some(&by.handle)) else {
        return Ok((by.clone(), by));
    };
    // Whether there is somebody with that handle is not for everybody.
    if !by.server_admin {
        return Err(admins_only().into());
    }
    Ok((by, store::account(tx, with_handle(tx, typed)?)?))
}

/// Who asks, when they are still signed in and a server admin, in the transaction that depends on it.
pub fn still_admin(tx: &store::Transaction, me: &SignedIn, now: Time) -> store::Result<Account> {
    auth::still_there(tx, me, now)?;
    let account = store::account(tx, me.id)?;
    if account.server_admin { Ok(account) } else { Err(admins_only().into()) }
}

fn admins_only() -> ApiError {
    ApiError::new(ErrorCode::Forbidden, "Only a server admin can do this.")
}

pub async fn sign_in_link(server: &Server, cx: &Cx, input: MakeSignInLink) -> Result<SignInLink, ApiError> {
    let me = cx.account()?.clone();
    let site = server.sites().first().unwrap_or(cx.site(server)?);
    let (token, now) = (auth::secret()?, server.clock.now());
    let url = format!("{}/link#{token}", site.address());
    let hash = auth::hash(&token);
    let made = server.accounts.write(move |tx, _| {
        let (by, of) = whose_link(tx, &me, input.account.as_deref(), now)?;
        Ok((store::add_sign_in_link(tx, of.id, Some(me.id), &hash, now)?, by.handle, of.handle))
    });
    let (expires_at, by, handle) = made.await?;
    log(format_args!("@{by} made a sign-in link for @{handle}"));
    Ok(SignInLink { url, expires_at, handle })
}

/// Whose account somebody means. Never by a number: in a workspace the same person has another one.
fn with_handle(tx: &store::Transaction, typed: &str) -> store::Result<i64> {
    let found = text::handle(typed).ok().map(|handle| store::account_with(tx, &handle)).transpose()?.flatten();
    let typed = typed.trim().trim_start_matches('@');
    let nobody = || {
        let text = format!("There is nobody called @{typed} on this server.");
        ApiError::new(ErrorCode::NotFound, text).at("account").into()
    };
    found.ok_or_else(nobody)
}

/// A workspace as somebody who is in it sees it from outside: what its sidebar would say. `None` when they are not in it, or
/// not any more.
pub async fn mine(app: &App, uid: store::Uid) -> Result<Option<MyWorkspace>, ApiError> {
    let (id, address) = (app.id, app.address.to_string());
    let mine = app.store.read(move |tx| {
        let Some((user, role)) = store::user_of_account(tx, &uid)? else { return Ok(None) };
        let Me { notify, .. } = store::me(tx, user)?;
        let channels = store::channels_of(tx, user)?.into_iter().filter(|channel| channel.archived_at.is_none());
        let heard = channels.filter_map(|channel| channel.me).filter(|me| match me.notify {
            Level::Default => notify != Notify::None,
            level => level != Level::None,
        });
        let (unread, mentions) =
            heard.fold((false, 0), |(unread, sum), me| (unread || me.unread_count > 0, sum + me.mention_count));
        let name = store::workspace(tx)?.name;
        Ok(Some(MyWorkspace { id, address, name, role, unread, mention_count: mentions.min(100) }))
    });
    Ok(mine.await?)
}
