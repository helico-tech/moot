use moot_api::{ApiError, AskProvider, Done, ErrorCode, OnlyQuestion, ToProvider};

use super::Cx;
use super::allow::going;
use super::passkey::{ENDS, here, only_here};
use crate::Server;
use crate::auth::{self, Shows, SignedIn, still_there};
use crate::provider::{self, Aim};
use crate::store::{self, Transaction};

/// Fails when this account is connected with the provider that the server has now.
async fn not_yet(server: &Server, account: i64) -> Result<(), ApiError> {
    let issuer = provider::of(server)?.issuer();
    if server.accounts.read(move |tx| store::connected_to(tx, account)).await? == Some(issuer) {
        return Err(ApiError::new(ErrorCode::Conflict, "Your account is connected already."));
    }
    Ok(())
}

pub async fn start(server: &Server, cx: &Cx, input: AskProvider) -> Result<ToProvider, ApiError> {
    provider::of(server)?;
    let (me, to) = (cx.account()?, provider::path(input.to)?);
    let question = input.secret.map(|secret| going(server, None, cx, &secret, "provider.connect")).transpose()?;
    not_yet(server, me.id).await?;
    provider::begin(server, cx, Aim::Connect { session: me.session()?.id, to, question: question.map(Box::new) })
}

pub async fn again(server: &Server, cx: &Cx, input: AskProvider) -> Result<ToProvider, ApiError> {
    provider::of(server)?;
    let to = provider::path(input.to)?;
    cx.site(server)?;
    let me = cx.account()?;
    // Also when somebody else's is behind the link: then the page says that it is over.
    let question = input.secret.as_deref().map(auth::hash);
    match auth::shows(server, me).await? {
        Shows::Provider => provider::begin(server, cx, Aim::Again { session: me.session()?.id, to, question }),
        Shows::Passkey => Err(auth::passkey_first()),
        Shows::OldProvider | Shows::Nothing => {
            Err(ApiError::new(ErrorCode::Conflict, "Your account is not connected."))
        }
    }
}

/// Whether they are connected, with this provider or an earlier one. Fails when they could not get in without it.
fn can_go(tx: &Transaction, me: &SignedIn, here: Option<&str>) -> store::Result<bool> {
    if store::connected_to(tx, me.id)?.is_none() {
        return Ok(false);
    }
    if !store::passkeys(tx, me, here)?.iter().any(|one| one.works_here) {
        return Err(ApiError::new(ErrorCode::Conflict, "Make a passkey first.").into());
    }
    Ok(true)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn connect(server: &Server, cx: &Cx, input: OnlyQuestion) -> Result<Asked, ApiError> {
        let name = provider::of(server)?.name().to_string();
        not_yet(server, cx.account()?.id).await?;
        Ok(Asked::new(input, Some(vec![name]))?)
    }

    pub async fn disconnect(server: &Server, cx: &Cx, input: OnlyQuestion) -> Result<Asked, ApiError> {
        let line = format!("{}. {}", provider::of(server)?.name(), ENDS);
        let (me, here) = (cx.account()?.clone(), here(server, cx));
        if server.accounts.read(move |tx| can_go(tx, &me, here.as_deref())).await? {
            Ok(Asked::new(input, Some(vec![line]))?)
        } else {
            Ok(Asked::already(input, Done {})?)
        }
    }
}

pub async fn disconnect(server: &Server, cx: &Cx, _: OnlyQuestion) -> Result<Done, ApiError> {
    provider::of(server)?;
    let me = cx.account()?.clone();
    let (here, now) = (here(server, cx), server.clock.now());
    let gone = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        if !can_go(tx, &me, here.as_deref())? {
            return Ok(Done {});
        }
        store::disconnect_from_provider(tx, me.id)?;
        only_here(tx, out, &me)?;
        Ok(Done {})
    });
    Ok(gone.await?)
}
