use moot_api::{ApiError, Done, ErrorCode, Nothing, ToProvider, UseProvider};

use super::Cx;
use super::passkey::{account_page, here, only_here};
use crate::auth::{self, Shows, still_there};
use crate::provider::{self, Aim};
use crate::{Server, store};

/// Only a browser can go to the provider, from the page that says so.
pub async fn connect(server: &Server, cx: &Cx, _: Nothing) -> Result<Done, ApiError> {
    provider::of(server)?;
    not_yet(server, cx.account()?.id).await?;
    Err(account_page(server, cx).await?)
}

/// Fails when this account is connected with the provider that the server has now.
async fn not_yet(server: &Server, account: i64) -> Result<(), ApiError> {
    let issuer = provider::of(server)?.issuer();
    if server.accounts.read(move |tx| store::connected_to(tx, account)).await? == Some(issuer) {
        return Err(ApiError::new(ErrorCode::Conflict, "Your account is connected already."));
    }
    Ok(())
}

pub async fn start(server: &Server, cx: &Cx, input: UseProvider) -> Result<ToProvider, ApiError> {
    provider::of(server)?;
    let to = provider::path(input.to)?;
    let me = auth::fresh(server, cx).await?;
    not_yet(server, me.id).await?;
    provider::begin(server, cx, Aim::Connect { session: me.session, to })
}

pub async fn again(server: &Server, cx: &Cx, input: UseProvider) -> Result<ToProvider, ApiError> {
    provider::of(server)?;
    let to = provider::path(input.to)?;
    cx.site(server)?;
    let me = cx.account()?;
    match auth::shows(server, me).await? {
        Shows::Provider => provider::begin(server, cx, Aim::Again { session: me.session, to }),
        Shows::Passkey => Err(auth::passkey_first()),
        Shows::OldProvider | Shows::Nothing => {
            Err(ApiError::new(ErrorCode::Conflict, "Your account is not connected."))
        }
    }
}

pub async fn disconnect(server: &Server, cx: &Cx, _: Nothing) -> Result<Done, ApiError> {
    provider::of(server)?;
    let me = auth::fresh(server, cx).await?.clone();
    let (here, now) = (here(cx), server.clock.now());
    let gone = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        if store::connected_to(tx, me.id)?.is_none() {
            return Ok(Done {});
        }
        if !store::passkeys(tx, &me, here.as_deref())?.iter().any(|one| one.works_here) {
            return Err(ApiError::new(ErrorCode::Conflict, "Make a passkey first.").into());
        }
        store::disconnect_from_provider(tx, me.id)?;
        only_here(tx, out, &me)?;
        Ok(Done {})
    });
    Ok(gone.await?)
}
