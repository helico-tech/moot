use std::sync::Arc;

use moot_api::{
    Account, AccountShown, AccountToken, ApiError, CreateAccountToken, Done, ErrorCode, Level, List, ListAccounts,
    MakeSignInLink, Me, MyWorkspace, NewAccountToken, Nothing, Notify, RevokeAccountToken, ServerAccount,
    SetServerAdmin, SignInLink, Time, UpdateAccount,
};

use super::{Cx, Page, token};
use crate::auth::SignedIn;
use crate::folder::settle;
use crate::log::event;
use crate::store::View;
use crate::{App, Server, auth, store, text, time};

/// The most workspaces in one answer.
const MOST: u32 = 1000;
/// How many access tokens of the server one account can have.
const MOST_TOKENS: u32 = 10;
/// How many handles are kept for one account. Else somebody takes many, and nobody else can have them.
const MOST_OLD_HANDLES: usize = 5;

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
        let of_a_bot = is_of_a_bot(&server, me.uid, &handle).await?;
        let written = server.accounts.write(move |tx, _| {
            auth::still_there(tx, &me, now)?;
            if store::account(tx, me.id)?.handle != handle {
                if of_a_bot || !store::handle_is_free(tx, &handle, Some(me.id), now)? {
                    return Err(taken().into());
                }
                let old = store::old_handles(tx, me.id, now)?;
                let is_back = old.iter().any(|(old, _)| *old == handle);
                if let Some((_, until)) = old.first().filter(|_| old.len() >= MOST_OLD_HANDLES && !is_back) {
                    let day = time::day(*until, now);
                    let text = format!(
                        "You changed your handle 5 times this month. Take an old one back, or wait until {day}."
                    );
                    return Err(ApiError::new(ErrorCode::Conflict, text).at("handle").into());
                }
                store::change_handle(tx, me.id, &handle, now)?;
            }
            Ok((store::account(tx, me.id)?, store::handles(tx, now)?))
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

fn taken() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle")
}

/// Whether a bot has this handle in a workspace that this account is in, or was. What is meant for the bot would go to them.
async fn is_of_a_bot(server: &Server, uid: store::Uid, handle: &str) -> Result<bool, ApiError> {
    for app in server.workspaces() {
        let handle = handle.to_string();
        let is_one = app
            .store
            .read(move |tx| Ok(store::known_here(tx, &uid)?.is_some() && store::is_handle_of_bot(tx, &handle)?));
        if is_one.await? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn list(server: &Server, _: &Cx, input: ListAccounts) -> Result<List<ServerAccount>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let all = server.accounts.read(move |tx| store::all_accounts(tx, page.after, page.most())).await?;
    Ok(page.list(all, |one| one.id))
}

pub async fn set_admin(
    server: &Server,
    cx: &Cx,
    input: SetServerAdmin,
    actor: store::Actor,
) -> Result<Account, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let server_admin = input.server_admin;
    let written = server.accounts.write(move |tx, out| {
        let (_, before) = who_becomes_admin(tx, &me, &input, now)?;
        if before.server_admin == server_admin {
            return Ok(before);
        }
        if !server_admin {
            // They may have made one for anybody, and could come back with it.
            store::remove_sign_in_links(tx)?;
        }
        store::set_server_admin(tx, before.id, server_admin)?;
        // What may manage does another thing from now on than what its person said yes to.
        store::forget_account_manage(tx, before.id)?;
        let role = if server_admin { "server_admin" } else { "account" };
        out.note(actor.on("account", before.id).of(before.id).role(role));
        store::account(tx, before.id)
    });
    Ok(written.await?)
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

/// With a name as it is kept, and with the days that one who may manage has.
fn cleaned(input: CreateAccountToken) -> Result<CreateAccountToken, ApiError> {
    let manage_days = token::days(input.may, input.manage_days)?;
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    Ok(CreateAccountToken { name, manage_days, ..input })
}

/// Whose it is, when they can have one more.
fn has_room(tx: &store::Transaction, me: &SignedIn, now: Time) -> store::Result<Account> {
    auth::still_there(tx, me, now)?;
    if store::account_tokens(tx, me.id, View { now, mine: None })?.len() >= MOST_TOKENS as usize {
        let text = format!("There are already {MOST_TOKENS} tokens. Revoke one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    store::account(tx, me.id)
}

pub async fn create_token(server: &Server, cx: &Cx, input: CreateAccountToken) -> Result<NewAccountToken, ApiError> {
    let (me, now, input) = (cx.account()?.clone(), server.clock.now(), cleaned(input)?);
    let secret = format!("{}{}", auth::SERVER_TOKEN, auth::secret()?);
    let hash = auth::hash(&secret);
    let made = server.accounts.write(move |tx, _| {
        has_room(tx, &me, now)?;
        let manage_until = token::until(input.manage_days, now);
        let new =
            store::NewAccountToken { account_id: me.id, name: &input.name, hash: &hash, may: input.may, manage_until };
        let id = store::add_account_token(tx, &new, now)?;
        store::account_token(tx, me.id, id, View { now, mine: None })
    });
    Ok(NewAccountToken { token: made.await?, secret })
}

pub async fn list_tokens(server: &Server, cx: &Cx, _: Nothing) -> Result<List<AccountToken>, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let items = server.accounts.read(move |tx| store::account_tokens(tx, me.id, View { now, mine: id_of(&me) }));
    let items = items.await?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST_TOKENS, truncated: false, next_cursor: None, items })
}

pub async fn revoke_token(server: &Server, cx: &Cx, input: RevokeAccountToken) -> Result<Done, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let revoked = server.accounts.write(move |tx, _| {
        auth::still_there(tx, &me, now)?;
        store::remove_account_token(tx, own_token(tx, &me, &input, now)?.id)
    });
    revoked.await?;
    Ok(Done {})
}

/// Of the token that somebody came with.
fn id_of(me: &SignedIn) -> Option<i64> {
    me.token().map(|key| key.id)
}

/// The token that somebody means: without an id the one that they ask with.
fn own_token(
    tx: &store::Transaction,
    me: &SignedIn,
    input: &RevokeAccountToken,
    now: Time,
) -> store::Result<AccountToken> {
    let mine = id_of(me);
    let id = input.token_id.or(mine).ok_or_else(token::which_one)?;
    store::account_token(tx, me.id, id, View { now, mine })
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create_token(server: &Server, cx: &Cx, input: CreateAccountToken) -> Result<Asked, ApiError> {
        let (me, now, input) = (cx.account()?.clone(), server.clock.now(), cleaned(input)?);
        let asked = server.accounts.read(move |tx| {
            let of = has_room(tx, &me, now)?.handle;
            let may = token::what_it_may(input.may, input.manage_days, now);
            let line = format!("{}, for @{of}, {may}", text::quoted(&input.name));
            Asked::new(input, Some(vec![line]))
        });
        Ok(asked.await?)
    }

    pub async fn revoke_token(server: &Server, cx: &Cx, input: RevokeAccountToken) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        let asked = server.accounts.read(move |tx| {
            let found = own_token(tx, &me, &input, now)?;
            let of = store::account(tx, me.id)?.handle;
            let lines = token::lines(&found.name, &of, found.last_used_at, found.current, now);
            Asked::new(RevokeAccountToken { token_id: Some(found.id), ..input }, Some(lines))
        });
        Ok(asked.await?)
    }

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
            // The web app says the same in its dialogs: `the_web_app_says_the_same`.
            let means = if input.server_admin {
                "Server admins make and delete workspaces, and make sign-in links. With such a link one can sign in as \
                 anybody here."
            } else {
                "Every sign-in link that nobody has used yet stops working. Make new ones."
            };
            // The account too: a handle can be somebody else's tomorrow, who is called the same.
            Ok(Asked::new(input, Some(vec![line.clone(), means.into()]))?.fixed(vec![line, of.id.to_string()]))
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

pub async fn sign_in_link(
    server: &Server,
    cx: &Cx,
    input: MakeSignInLink,
    actor: store::Actor,
) -> Result<SignInLink, ApiError> {
    let me = cx.account()?.clone();
    let site = server.sites().first().unwrap_or(cx.site(server)?);
    let (token, now) = (auth::secret()?, server.clock.now());
    let url = format!("{}/link#{token}", site.address());
    let (hash, for_program) = (auth::hash(&token), cx.browser.for_token.is_some());
    let made = server.accounts.write(move |tx, out| {
        let (_, of) = whose_link(tx, &me, input.account.as_deref(), now)?;
        out.note(actor.on("account", of.id).of(of.id));
        Ok((store::add_sign_in_link(tx, of.id, Some(me.id), for_program, &hash, now)?, of.handle))
    });
    let (expires_at, handle) = made.await?;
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
        let (role, mention_count) = (Some(role), mentions.min(100));
        let (deleted_at, gone_at, deleted_by_handle) = (None, None, None);
        Ok(Some(MyWorkspace { id, address, name, role, unread, mention_count, deleted_at, gone_at, deleted_by_handle }))
    });
    Ok(mine.await?)
}
