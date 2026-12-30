use moot_api::{ApiError, AskProvider, Done, OnlyQuestion, ToProvider};

use super::Cx;
use super::allow::going;
use super::passkey::here;
use crate::provider::{self, Aim};
use crate::{Server, auth, credentials, oidc};

pub async fn start(server: &Server, cx: &Cx, input: AskProvider) -> Result<ToProvider, ApiError> {
    let issuer = provider::of(server)?.issuer();
    let (me, to) = (cx.account()?, provider::path(input.to)?);
    let question = input.secret.map(|secret| going(server, None, cx, &secret, "provider.connect")).transpose()?;
    let id = me.id;
    let generation = server.attempts.connecting(id, server.clock.now())?;
    server.accounts.read(move |tx| credentials::not_connected(tx, id, &issuer)).await?;
    provider::begin(
        server,
        cx,
        Aim::Connect { generation, session: me.session()?.id, to, question: question.map(Box::new) },
    )
}

pub async fn again(server: &Server, cx: &Cx, input: AskProvider) -> Result<ToProvider, ApiError> {
    provider::of(server)?;
    let to = provider::path(input.to)?;
    cx.site(server)?;
    let me = cx.account()?;
    // Also when somebody else's is behind the link: then the page says that it is over.
    let question = input.secret.as_deref().map(auth::hash);
    let aim = oidc::again(auth::shows(server, me).await?, me, to, question)?;
    provider::begin(server, cx, aim)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn connect(server: &Server, cx: &Cx, input: OnlyQuestion) -> Result<Asked, ApiError> {
        let provider = provider::of(server)?;
        let (issuer, name, id) = (provider.issuer(), provider.name().to_owned(), cx.account()?.id);
        Ok(server.accounts.read(move |tx| credentials::ask_connect(tx, id, &issuer, &name, input)).await?)
    }

    pub async fn disconnect(server: &Server, cx: &Cx, input: OnlyQuestion) -> Result<Asked, ApiError> {
        let name = provider::of(server)?.name().to_owned();
        let (me, here) = (cx.account()?.clone(), here(server, cx));
        Ok(server.accounts.read(move |tx| credentials::ask_disconnect(tx, &me, here.as_deref(), &name, input)).await?)
    }
}

pub async fn disconnect(server: &Server, cx: &Cx, _: OnlyQuestion) -> Result<Done, ApiError> {
    provider::of(server)?;
    let me = cx.account()?.clone();
    let (here, now) = (here(server, cx), server.clock.now());
    let attempts = server.attempts.clone();
    Ok(server
        .accounts
        .write(move |tx, out| {
            if credentials::disconnect(tx, out, &me, here.as_deref(), now)? {
                attempts.disconnected(me.id);
            }
            Ok(Done {})
        })
        .await?)
}
