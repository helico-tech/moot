use moot_api::{Account, ApiError, ErrorCode, Finish, Nothing, PickDemoPerson, Start, UseSignInLink};

use super::Cx;
use crate::auth::Opening;
use crate::passkeys::{self, What};
use crate::{Server, auth, store, text};

pub async fn start(server: &Server, cx: &Cx, _: Nothing) -> Result<Start, ApiError> {
    let site = cx.site(server)?;
    let (options, state) = passkeys::ask_for_one(site)?;
    Ok(Start { attempt: server.attempts.add(site, What::SignIn(state), server.clock.now())?, options })
}

pub async fn finish(server: &Server, cx: &Cx, input: Finish) -> Result<Account, ApiError> {
    let site = cx.site(server)?;
    passkeys::check_size(&input.credential)?;
    let now = server.clock.now();
    let What::SignIn(state) = server.attempts.take(&input.attempt, site, now)? else {
        return Err(passkeys::too_late());
    };
    let claim = passkeys::claim(site, input.credential)?;
    // Only one of the account that the answer names.
    let (uid, id, host) = (claim.uid, claim.credential_id.clone(), site.host().to_string());
    let look =
        move |tx: &store::Transaction| Ok(store::known_passkey(tx, &id, &host)?.filter(|known| known.uid == uid));
    let known = server.accounts.read(look.clone()).await?.ok_or_else(passkeys::unknown)?;
    let shown = passkeys::prove(site, &claim, state, &known.passkey)?.ok_or_else(passkeys::unknown)?;

    let (session, opening) = Opening::of(server, cx)?;
    let account = server.accounts.write(move |tx, out| {
        // Checking it took a while: it may have been removed.
        let Some(mut known) = look(tx)? else { return Ok(None) };
        known.passkey.update_credential(&shown);
        store::use_passkey(tx, &known, now)?;
        opening.open(tx, out, known.account_id, Some(known.id))?;
        store::account(tx, known.account_id).map(Some)
    });
    let account = account.await?.ok_or_else(passkeys::unknown)?;
    cx.browser.keep(&session);
    Ok(account)
}

pub async fn use_link(server: &Server, cx: &Cx, input: UseSignInLink) -> Result<Account, ApiError> {
    cx.site(server)?;
    let (token, now) = (auth::hash(&input.token), server.clock.now());
    enter(server, cx, move |tx| store::use_sign_in_link(tx, &token, now)).await
}

pub async fn demo(server: &Server, cx: &Cx, input: PickDemoPerson) -> Result<Account, ApiError> {
    if !server.demo {
        return Err(auth::nothing_here());
    }
    cx.site(server)?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    let nobody = ApiError::new(ErrorCode::NotFound, format!("There is nobody called @{handle}."));
    enter(server, cx, move |tx| store::account_with(tx, &handle)?.ok_or_else(|| nobody.into())).await
}

/// Signs somebody in without a passkey: `who` says whom, in the same transaction.
async fn enter(
    server: &Server,
    cx: &Cx,
    who: impl FnOnce(&store::Transaction) -> store::Result<i64> + Send + 'static,
) -> Result<Account, ApiError> {
    let (session, opening) = Opening::of(server, cx)?;
    let account = server.accounts.write(move |tx, out| {
        let id = who(tx)?;
        opening.open(tx, out, id, None)?;
        store::account(tx, id)
    });
    let account = account.await?;
    cx.browser.keep(&session);
    Ok(account)
}

pub async fn logout(server: &Server, cx: &Cx, _: Nothing) -> Result<Nothing, ApiError> {
    let (session, id) = (cx.account()?.session, cx.account()?.id);
    let end = server.accounts.write(move |tx, out| {
        store::end_session(tx, session)?;
        out.check.push(id);
        Ok(())
    });
    end.await?;
    cx.browser.forget();
    Ok(Nothing {})
}
