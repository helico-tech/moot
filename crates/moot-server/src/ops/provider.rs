use moot_api::{ApiError, ErrorCode, Nothing, ToProvider, UseProvider};

use super::Cx;
use super::passkey::{here, only_here};
use crate::auth::{self, Shows, still_there};
use crate::provider::{self, Aim};
use crate::{Server, store};

pub async fn connect(server: &Server, cx: &Cx, input: UseProvider) -> Result<ToProvider, ApiError> {
    let issuer = provider::of(server)?.issuer();
    let to = provider::path(input.to)?;
    let me = auth::fresh(server, cx).await?;
    let id = me.id;
    if server.accounts.read(move |tx| store::connected_to(tx, id)).await? == Some(issuer) {
        return Err(ApiError::new(ErrorCode::Conflict, "Your account is connected already."));
    }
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

pub async fn disconnect(server: &Server, cx: &Cx, _: Nothing) -> Result<Nothing, ApiError> {
    provider::of(server)?;
    let me = auth::fresh(server, cx).await?.clone();
    let (here, now) = (here(cx), server.clock.now());
    let gone = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        if store::connected_to(tx, me.id)?.is_none() {
            return Ok(Nothing {});
        }
        if !store::passkeys(tx, &me, here.as_deref())?.iter().any(|one| one.works_here) {
            return Err(ApiError::new(ErrorCode::Conflict, "Make a passkey first.").into());
        }
        store::disconnect_from_provider(tx, me.id)?;
        only_here(tx, out, &me)?;
        Ok(Nothing {})
    });
    Ok(gone.await?)
}
