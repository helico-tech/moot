use std::sync::Arc;

use moot_api::{
    Account, AccountShown, AccountToken, ApiError, CreateAccountToken, Done, List, ListAccounts, MakeSignInLink,
    MyWorkspace, NewAccountToken, Nothing, RevokeAccountToken, ServerAccount, SetServerAdmin, SignInLink,
    UpdateAccount,
};

use super::Cx;
use crate::folder::settle;
use crate::log::event;
use crate::{App, Server, auth, directory, membership, store, tokens};

use crate::credentials::{make_link, whose_link};
pub use crate::directory::{by_name, still_admin};

pub async fn show(server: &Server, cx: &Cx, _: Nothing) -> Result<AccountShown, ApiError> {
    let me = cx.account()?;
    let (id, soonest, clock) = (me.id, server.soonest(), server.clock.clone());
    let issuer = server.provider.as_ref().map(|one| one.issuer());
    let (account, places, deleted, connected, sign_in_links) = server
        .accounts
        .read(move |tx| {
            let connected = issuer.is_some() && store::connected_to(tx, id)? == issuer;
            let deleted = store::deleted_workspaces_of(tx, id, soonest)?;
            Ok((
                store::account(tx, id)?,
                store::workspaces_of(tx, id)?,
                deleted,
                connected,
                store::links_made(tx, id, clock.now())?,
            ))
        })
        .await?;
    let mut items = deleted;
    for app in server.workspaces().into_iter().filter(|app| places.contains(&app.id)) {
        items.extend(mine(&app, me.uid).await?);
    }
    let server_wrong = account.server_admin.then(|| server.health.wrong(server));
    Ok(AccountShown {
        account,
        connected,
        server_wrong,
        sign_in_links,
        workspaces: by_name(items, |one| (&one.name, one.id)).items,
    })
}

/// Writes it in the server's database, and then in each workspace: contract.md, section 2, "When a write needs both databases".
pub async fn update(server: &Server, cx: &Cx, input: UpdateAccount) -> Result<Account, ApiError> {
    let (me, server) = (cx.account()?.clone(), server.clone());
    let handle = directory::requested_handle(input)?;
    auth::to_the_end(async move {
        let _turn = server.turn.clone().lock_owned().await;
        let of_a_bot = is_of_a_bot(&server, me.uid, &handle).await?;
        let clock = server.clock.clone();
        let written = server.accounts.write(move |tx, _| {
            let now = clock.now();
            let account = directory::update_account(tx, &me, &handle, of_a_bot, now)?;
            Ok((account, store::handles(tx, now)?))
        });
        let (account, handles) = written.await?;
        let handles = Arc::new(handles);
        server.step().await;
        // Also when it is the one they had: then it puts right what an earlier one left. Where they are not, nothing changes.
        for app in server.workspaces() {
            let handles = handles.clone();
            // The next start does it again, so nothing has failed for whoever asked.
            if let Err(e) = app.store.write(move |tx, out| settle(tx, out, &handles, None)).await {
                let (workspace, account) = (app.id, Some(account.id));
                event::db::not_copied { what: "handle", workspace, account, user: None, cause: (&e).into() }.log();
            }
            server.step().await;
        }
        Ok(account)
    })
    .await
}

/// Whether a bot has this handle in a workspace that this account is in, or was. What is meant for the bot would go to them.
async fn is_of_a_bot(server: &Server, uid: store::Uid, handle: &str) -> Result<bool, ApiError> {
    for app in server.workspaces() {
        let handle = handle.to_string();
        let is_one = app.store.read(move |tx| membership::handle_of_bot(tx, &uid, &handle));
        if is_one.await? == Some(true) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn list(server: &Server, cx: &Cx, input: ListAccounts) -> Result<List<ServerAccount>, ApiError> {
    let (me, clock) = (cx.account()?.clone(), server.clock.clone());
    Ok(server.accounts.read(move |tx| directory::list_accounts(tx, &me, input, clock.now())).await?)
}

pub async fn set_admin(
    server: &Server,
    cx: &Cx,
    input: SetServerAdmin,
    actor: store::Actor,
) -> Result<Account, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    Ok(server.accounts.write(move |tx, out| directory::set_admin(tx, out, &me, input, actor, now)).await?)
}

pub async fn create_token(server: &Server, cx: &Cx, input: CreateAccountToken) -> Result<NewAccountToken, ApiError> {
    let make = tokens::create_account_token(cx.account()?.clone(), input, server.clock.now())?;
    Ok(server.accounts.write(make).await?)
}

pub async fn list_tokens(server: &Server, cx: &Cx, _: Nothing) -> Result<List<AccountToken>, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    Ok(server.accounts.read(move |tx| tokens::list_account_tokens(tx, &me, now)).await?)
}

pub async fn revoke_token(server: &Server, cx: &Cx, input: RevokeAccountToken) -> Result<Done, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    Ok(server.accounts.write(move |tx, _| tokens::revoke_account_token(tx, &me, input, now)).await?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create_token(server: &Server, cx: &Cx, input: CreateAccountToken) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        Ok(server.accounts.read(move |tx| tokens::ask_create(tx, &me, input, now)).await?)
    }

    pub async fn revoke_token(server: &Server, cx: &Cx, input: RevokeAccountToken) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        Ok(server.accounts.read(move |tx| tokens::ask_revoke(tx, &me, input, now)).await?)
    }

    pub async fn set_admin(server: &Server, cx: &Cx, input: SetServerAdmin) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        Ok(server.accounts.read(move |tx| directory::ask_set_admin(tx, &me, input, now)).await?)
    }

    pub async fn sign_in_link(server: &Server, cx: &Cx, input: MakeSignInLink) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        let asked = server.accounts.read(move |tx| {
            let of = whose_link(tx, &me, input.account.as_deref(), now)?;
            let line = format!("@{0}. Whoever opens the link is @{0}.", of.handle);
            let input = MakeSignInLink { account: Some(of.handle), ..input };
            Ok(Asked::new(input, Some(vec![line.clone()]))?.fixed(vec![line, of.id.to_string()]))
        });
        Ok(asked.await?)
    }
}

pub async fn sign_in_link(
    server: &Server,
    cx: &Cx,
    input: MakeSignInLink,
    actor: store::Actor,
) -> Result<SignInLink, ApiError> {
    let me = cx.account()?.clone();
    let site = server.sites().first().unwrap_or(cx.site(server)?);
    let make = make_link(me, input.account, site, actor, cx.browser.for_token.is_some(), server.clock.now())?;
    Ok(server.accounts.write(make).await?)
}

/// A workspace as somebody who is in it sees it from outside: what its sidebar would say. `None` when they are not in it, or
/// not any more.
pub async fn mine(app: &App, uid: store::Uid) -> Result<Option<MyWorkspace>, ApiError> {
    let (id, address) = (app.id, app.address.to_string());
    let mine = app.store.read(move |tx| crate::membership::mine(tx, &uid, id, address));
    Ok(mine.await?)
}
