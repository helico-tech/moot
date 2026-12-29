use moot_api::{
    Account, ApiError, Done, ErrorCode, Finish, List, Nothing, PickDemoPerson, RevokeSession, Session, Start,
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
use crate::{Server, auth, push, session, store, text};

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
    let look = session::lookup_passkey(site.clone(), credential, only)?;
    let now = server.clock.now();
    let shown = server.accounts.read(look).await?.verify(state)?;
    let (session, opening) = Opening::of(server, cx)?;
    let signed_in = server.accounts.write(move |tx, out| shown.open(tx, out, &opening, now));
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
    Ok(server.accounts.read(move |tx| session::list(tx, &me, now)).await?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;
    use crate::time;

    pub async fn revoke_session(server: &Server, cx: &Cx, input: RevokeSession) -> Result<Asked, ApiError> {
        let (me, now) = (cx.account()?.clone(), server.clock.now());
        let asked = server.accounts.read(move |tx| {
            let session = session::own(tx, &me, input.session_id, now)?;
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
    let current = server.accounts.write(move |tx, out| session::revoke(tx, out, &me, id, now)).await?;
    push::end_old(server).await;
    if current {
        cx.browser.forget();
    }
    Ok(Done {})
}

pub async fn logout(server: &Server, cx: &Cx, _: Nothing) -> Result<Done, ApiError> {
    let me = cx.account()?.clone();
    let browser = server.accounts.write(move |tx, out| session::logout(tx, out, &me)).await?;
    if browser {
        push::end_old(server).await;
        cx.browser.forget();
    }
    Ok(Done {})
}
