use moot_api::{
    Account, ApiError, Done, ErrorCode, Finish, List, Nothing, PickDemoPerson, RevokeSession, Session, Start, Time,
    ToProvider, UseProvider, UseSignInLink,
};

use serde_json::{Map, Value};
use webauthn_rs::prelude::DiscoverableAuthentication;

use super::Cx;
use crate::auth::{Opening, SignedIn};
use crate::log::event;
use crate::passkeys::{self, Site, What, Whose};
use crate::provider::{self, Aim};
use crate::store::Uid;
use crate::{Server, auth, push, store, text};

pub async fn start(server: &Server, cx: &Cx, _: Nothing) -> Result<Start, ApiError> {
    let site = cx.site(server)?;
    let (options, state) = passkeys::ask_for_one(site)?;
    let attempt = server.attempts.add(Whose::of(cx), site, What::SignIn(state), server.clock.now())?;
    Ok(Start { attempt, options })
}

pub async fn finish(server: &Server, cx: &Cx, input: Finish) -> Result<Account, ApiError> {
    let site = cx.site(server)?;
    passkeys::check_size(&input.credential)?;
    let now = server.clock.now();
    let What::SignIn(state) = server.attempts.take(&input.attempt, site, now)? else {
        return Err(passkeys::too_late());
    };
    let (session, me) = show_passkey(server, cx, site, state, input.credential, None).await?;
    let account = server.accounts.read(move |tx| store::account(tx, me.id)).await?;
    event::auth::signed_in { account: account.id, with: "passkey" }.log();
    cx.browser.keep(&session);
    Ok(account)
}

/// Checks what a browser answered to `state`, and opens a session of whose passkey it is, or renews the one that the browser has. Its
/// secret is for the browser. `only`: it has to be a passkey of this account.
pub async fn show_passkey(
    server: &Server,
    cx: &Cx,
    site: &Site,
    state: DiscoverableAuthentication,
    credential: Map<String, Value>,
    only: Option<Uid>,
) -> Result<(String, SignedIn), ApiError> {
    let (claim, now) = (passkeys::claim(site, credential)?, server.clock.now());
    // Only one of the account that the answer names.
    let (uid, id, host) = (claim.uid, claim.credential_id.clone(), site.host().to_string());
    if only.is_some_and(|only| only != uid) {
        return Err(passkeys::unknown());
    }
    let look =
        move |tx: &store::Transaction| Ok(store::known_passkey(tx, &id, &host)?.filter(|known| known.uid == uid));
    let known = server.accounts.read(look.clone()).await?.ok_or_else(passkeys::unknown)?;
    let shown = passkeys::prove(site, &claim, state, &known.passkey)?.ok_or_else(passkeys::unknown)?;

    let (session, opening) = Opening::of(server, cx)?;
    let hash = auth::hash(&session);
    let signed_in = server.accounts.write(move |tx, out| {
        // Checking it took a while: it may have been removed.
        let Some(mut known) = look(tx)? else { return Ok(None) };
        known.passkey.update_credential(&shown);
        store::use_passkey(tx, &known, now)?;
        opening.open(tx, out, known.account_id, Some(known.id))?;
        store::session(tx, &hash, now)
    });
    Ok((session, signed_in.await?.ok_or_else(passkeys::unknown)?))
}

pub async fn use_link(server: &Server, cx: &Cx, input: UseSignInLink) -> Result<Account, ApiError> {
    cx.site(server)?;
    let (token, now) = (auth::hash(&input.token), server.clock.now());
    enter(server, cx, "link", move |tx| store::use_sign_in_link(tx, &token, now)).await
}

pub async fn use_provider(server: &Server, cx: &Cx, input: UseProvider) -> Result<ToProvider, ApiError> {
    provider::of(server)?;
    provider::begin(server, cx, Aim::SignIn { to: provider::path(input.to)? })
}

pub async fn demo(server: &Server, cx: &Cx, input: PickDemoPerson) -> Result<Account, ApiError> {
    if !server.demo {
        return Err(super::no_operation("auth.demo"));
    }
    cx.site(server)?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    let nobody = ApiError::new(ErrorCode::NotFound, format!("There is nobody called @{handle}."));
    enter(server, cx, "demo", move |tx| store::account_with(tx, &handle)?.ok_or_else(|| nobody.into())).await
}

/// Signs somebody in without a passkey: `who` says whom, in the same transaction.
async fn enter(
    server: &Server,
    cx: &Cx,
    with: &'static str,
    who: impl FnOnce(&store::Transaction) -> store::Result<i64> + Send + 'static,
) -> Result<Account, ApiError> {
    let (session, opening) = Opening::of(server, cx)?;
    let account = server.accounts.write(move |tx, out| {
        let id = who(tx)?;
        opening.open(tx, out, id, None)?;
        store::account(tx, id)
    });
    let account = account.await?;
    event::auth::signed_in { account: account.id, with }.log();
    cx.browser.keep(&session);
    Ok(account)
}

pub async fn list_sessions(server: &Server, cx: &Cx, _: Nothing) -> Result<List<Session>, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let items = server.accounts.read(move |tx| store::sessions(tx, &me, now)).await?;
    Ok(List { count: items.len() as u32, limit: store::SESSIONS, truncated: false, next_cursor: None, items })
}

/// The session with this id, if it is theirs.
fn own(tx: &store::Transaction, me: &SignedIn, id: i64, now: Time) -> store::Result<Session> {
    let none = || ApiError::new(ErrorCode::NotFound, "You are not signed in there.");
    Ok(store::sessions(tx, me, now)?.into_iter().find(|one| one.id == id).ok_or_else(none)?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;
    use crate::time;

    pub async fn revoke_session(server: &Server, cx: &Cx, input: RevokeSession) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        let asked = server.accounts.read(move |tx| {
            let session = own(tx, &me, input.session_id, now)?;
            let device = text::device(&session.user_agent);
            let line = format!("{device}, last used {}", time::ago(session.last_used_at, now));
            let own = session.current.then(|| "This is the one that you are using.".to_string());
            let lines = [line].into_iter().chain(own.clone()).collect();
            // When it was last used moves by itself.
            Ok(Asked::new(input, Some(lines))?.fixed([device].into_iter().chain(own).collect()))
        });
        Ok(asked.await?)
    }
}

pub async fn revoke_session(server: &Server, cx: &Cx, input: RevokeSession) -> Result<Done, ApiError> {
    let (me, now, id) = (cx.account()?.clone(), server.clock.now(), input.session_id);
    let current = me.session_id() == Some(id);
    let end = server.accounts.write(move |tx, out| {
        auth::still_there(tx, &me, now)?;
        own(tx, &me, id, now)?;
        store::end_session(tx, id)?;
        // Whoever was in it may have made some, for others too when this is a server admin.
        store::remove_sign_in_links_of(tx, me.id)?;
        out.check.push(me.id);
        Ok(())
    });
    end.await?;
    push::end_old(server).await;
    if current {
        cx.browser.forget();
    }
    Ok(Done {})
}

pub async fn logout(server: &Server, cx: &Cx, _: Nothing) -> Result<Done, ApiError> {
    let me = cx.account()?;
    // A program ends its own key and nothing else: the links are of the browsers.
    if let Some(key) = me.token() {
        let id = key.id;
        server.accounts.write(move |tx, _| store::remove_account_token(tx, id)).await?;
        return Ok(Done {});
    }
    let (session, id) = (me.session()?.id, me.id);
    let end = server.accounts.write(move |tx, out| {
        store::end_session(tx, session)?;
        // They may have been made in it, on a computer that others use too.
        store::remove_sign_in_links_of(tx, id)?;
        out.check.push(id);
        Ok(())
    });
    end.await?;
    push::end_old(server).await;
    cx.browser.forget();
    Ok(Done {})
}
