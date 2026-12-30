use moot_api::{
    Account, ApiError, CreateInvite, Done, ErrorCode, FinishPasskey, Invite, InviteLink, InviteShown, List,
    MyWorkspace, NewInvite, Nothing, RevokeInvite, Start, StartInvite, Time, ToProvider,
};

use serde_json::Value;
use url::Url;

use super::{Cx, account, invalid};
use crate::auth::{Opening, Way, add_person};
use crate::log::event;
use crate::passkeys::{self, Person, What, Whose};
use crate::provider::{self, Aim};
use crate::store::{self, Handles, Transaction, Uid};
use crate::{App, Server, auth, invitations, membership, text};

pub async fn create(app: &App, cx: &Cx, input: CreateInvite, actor: store::Actor) -> Result<NewInvite, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let site = cx
        .browser
        .address
        .clone()
        .ok_or_else(|| invalid("This request doesn’t say at which address people open moot."))?;
    Ok(app.store.write(move |tx, out| invitations::create(tx, out, &caller, input, actor, now, &site)).await?)
}

pub async fn list(app: &App, cx: &Cx, _: Nothing) -> Result<List<Invite>, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    Ok(app.store.read(move |tx| invitations::list(tx, &caller, now)).await?)
}

pub async fn revoke(app: &App, cx: &Cx, input: RevokeInvite, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    Ok(app.store.write(move |tx, out| invitations::revoke(tx, out, &caller, input, actor, now)).await?)
}

pub mod asks {
    use super::*;
    use crate::preview::Asked;

    pub async fn create(app: &App, _: &Cx, input: CreateInvite) -> Result<Asked, ApiError> {
        let now = app.clock.now();
        Ok(app.store.read(move |tx| invitations::asks::create(tx, input, now)).await?)
    }

    pub async fn revoke(app: &App, cx: &Cx, input: RevokeInvite) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        Ok(app.store.read(move |tx| invitations::asks::revoke(tx, &caller, input, now)).await?)
    }
}

/// An invite link of this server, with its workspace and its secret: contract.md, section 4, "invite, on the server". No error has the
/// secret in it.
fn ours(cx: &Cx, link: &str) -> Result<(Url, String, String), ApiError> {
    crate::directory::invite_link(cx.browser.address.as_deref(), cx.browser.host.as_deref(), link)
}

/// The workspace that it leads to, and the hash of its secret.
fn behind(server: &Server, cx: &Cx, link: &str) -> Result<(App, [u8; 32]), ApiError> {
    let (_, workspace, secret) = ours(cx, link)?;
    // For an address that nobody has it is one without invites: the same answer, after the same work.
    Ok((server.at(&workspace), auth::hash(&secret)))
}

/// For whoever wants to join and has no account here: the way in is the link itself, where one joins or makes the account. They sent it,
/// so this tells them nothing. Only one that leads here: nobody is sent to another site.
pub fn or_open_it(e: ApiError, cx: &Cx, input: Option<&Value>) -> ApiError {
    let link = input.and_then(|input| input["url"].as_str()).and_then(|link| ours(cx, link).ok());
    ApiError { open_url: link.map(|(url, ..)| String::from(url).into()), ..e }
}

pub async fn show(server: &Server, cx: &Cx, input: InviteLink) -> Result<InviteShown, ApiError> {
    let ((app, token), now) = (behind(server, cx, &input.url)?, server.clock.now());
    let uid = cx.asks.account.as_ref().map(|me| me.uid);
    let shown = app.store.read(move |tx| membership::show_invite(tx, &token, now, uid.as_ref()));
    Ok(shown.await?)
}

pub async fn start(app: &App, cx: &Cx, input: StartInvite) -> Result<Start, ApiError> {
    let site = cx.site(app)?;
    let (token, handle, name) = may_come(app, &input).await?;
    let uid = auth::uid()?;
    let (options, made) = passkeys::ask_for_new(site, &uid, &handle, &name, Vec::new())?;
    let what = What::Invite { workspace: app.id, token, person: Person { uid, handle, name, made } };
    Ok(Start { attempt: app.attempts.add(Whose::of(cx), site, what, app.clock.now())?, options })
}

pub async fn finish(app: &App, cx: &Cx, input: FinishPasskey) -> Result<Account, ApiError> {
    let site = cx.site(app)?;
    let called = text::name(&input.name).map_err(|e| e.at("name"))?;
    passkeys::check_size(&input.credential)?;
    let (token, person) = match app.attempts.take(&input.attempt, site, app.clock.now())? {
        What::Invite { workspace, token, person } if workspace == app.id => (token, person),
        _ => return Err(passkeys::too_late()),
    };
    let Person { uid, handle, name, made } = person;
    let new = passkeys::new_one(site, &made, input.credential, called)?;
    let_in(app, cx, token, (uid, handle, name), Way::Passkey(Box::new(new))).await
}

pub async fn use_provider(app: &App, cx: &Cx, input: StartInvite) -> Result<ToProvider, ApiError> {
    provider::of(app)?;
    let (token, handle, name) = may_come(app, &input).await?;
    provider::begin(app, cx, Aim::Join { workspace: app.address.clone(), token, handle, name })
}

/// Makes an account for somebody with an invite, and puts them in the workspace.
pub async fn let_in(
    app: &App,
    cx: &Cx,
    token: [u8; 32],
    (uid, handle, name): (Uid, String, String),
    way: Way,
) -> Result<Account, ApiError> {
    let with = if matches!(way, Way::Passkey(_)) { "passkey" } else { "provider" };
    let ((session, opening), app) = (Opening::of(app, cx)?, app.clone());
    let account = auth::to_the_end(async move {
        let _turn = app.my_turn().await?;
        // It took a while to get here: somebody else may have had the last use, or the handle.
        works(&app, token).await?;
        no_bot(&app, &handle).await?;
        let now = app.clock.now();
        let account = app.accounts.write(move |tx, out| {
            free(tx, &handle, now)?;
            let account = add_person(tx, out, (uid, &handle, &name), false, &way, &opening)?;
            Ok((account, store::handles(tx, now)?))
        });
        let (account, handles) = account.await?;
        app.step().await;
        bring_in(&app, token, uid, account.clone(), handles).await?;
        Ok(account)
    });
    let account = account.await?;
    event::auth::signed_in { account: account.id, with }.log();
    cx.browser.keep(&session);
    Ok(account)
}

/// The same for somebody who has an account.
pub async fn join(server: &Server, cx: &Cx, input: InviteLink) -> Result<MyWorkspace, ApiError> {
    let (me, (app, token)) = (cx.account()?.clone(), behind(server, cx, &input.url)?);
    auth::to_the_end(async move {
        let _turn = app.my_turn().await?;
        let (id, uid, now) = (me.id, me.uid, app.clock.now());
        let account = app.accounts.read(move |tx| {
            auth::still_there(tx, &me, now)?;
            Ok((store::account(tx, id)?, store::handles(tx, now)?))
        });
        let (account, handles) = account.await?;
        bring_in(&app, token, uid, account, handles).await?;
        // Whoever was taken out in this very moment is not in it.
        account::mine(&app, uid).await?.ok_or_else(auth::no_workspace)
    })
    .await
}

/// Makes the user of this account in the workspace, and lets the server know. Whoever calls it holds the `turn`. For somebody who
/// is in it already nothing changes, but that the server hears of it again.
async fn bring_in(app: &App, token: [u8; 32], uid: Uid, account: Account, handles: Handles) -> Result<(), ApiError> {
    let id = account.id;
    let who = membership::Person::of(&account, uid);
    let now = app.clock.now();
    let written = app.store.write(move |tx, out| membership::bring_in(tx, out, &token, &who, &handles, now));
    written.await?;
    app.step().await;
    let workspace = app.id;
    // The next start does it again, so nothing has failed for whoever asked.
    if let Err(e) = app.accounts.write(move |tx, _| store::add_membership(tx, id, workspace)).await {
        let (what, account) = ("is_in", Some(id));
        event::db::not_copied { what, workspace, account, user: None, cause: (&e).into() }.log();
    }
    app.step().await;
    Ok(())
}

/// The hash of the token, the handle and the name of somebody new, when the invite lets them in with that handle.
async fn may_come(app: &App, input: &StartInvite) -> Result<([u8; 32], String, String), ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    let token = auth::hash(&input.token);
    works(app, token).await?;
    no_bot(app, &handle).await?;
    let (wanted, now) = (handle.clone(), app.clock.now());
    app.accounts.read(move |tx| free(tx, &wanted, now)).await?;
    Ok((token, handle, name))
}

/// Whether the invite with this token still lets somebody in.
async fn works(app: &App, token: [u8; 32]) -> Result<(), ApiError> {
    let now = app.clock.now();
    Ok(app.store.read(move |tx| store::invite_behind(tx, &token, now).map(drop)).await?)
}

/// Whether no bot of the workspace has this handle: else what is meant for the bot goes to them.
async fn no_bot(app: &App, handle: &str) -> Result<(), ApiError> {
    let wanted = handle.to_string();
    if app.store.read(move |tx| store::is_handle_of_bot(tx, &wanted)).await? {
        return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle"));
    }
    Ok(())
}

/// Whether no account has this handle, and it is not kept for one.
fn free(tx: &Transaction, handle: &str, now: Time) -> store::Result<()> {
    if !store::handle_is_free(tx, handle, None, now)? {
        let text = "That handle is taken. If it is yours, sign in.";
        return Err(ApiError::new(ErrorCode::Conflict, text).at("handle").into());
    }
    Ok(())
}
