use moot_api::{ApiError, CreateWebhook, DeleteWebhook, Done, List, NewWebhook, Nothing, Webhook};

use super::Cx;
use crate::webhooks::{self, Bot, CheckedOutgoing, Outgoing, Wanted};
use crate::{App, auth, hooks, store};

async fn check(app: &App, hook: Outgoing, runs_the_server: bool) -> Result<CheckedOutgoing, ApiError> {
    hooks::check(app, hook.url(), runs_the_server).await.map_err(|e| e.at("url"))?;
    Ok(CheckedOutgoing(hook))
}

pub async fn create(app: &App, cx: &Cx, input: CreateWebhook, actor: store::Actor) -> Result<NewWebhook, ApiError> {
    let (caller, runs_the_server) = (cx.caller()?.clone(), cx.account()?.server_admin);
    match webhooks::wanted(input)? {
        Wanted::Incoming(hook) => {
            let (url, hash) = webhooks::post_url(cx.browser.address.as_deref(), &app.address)?;
            let (app, now) = (app.clone(), app.clock.now());
            let webhook = auth::to_the_end(async move {
                let _turn = app.my_turn().await?;
                let accounts = app.accounts.read(move |tx| store::handles(tx, now)).await?;
                Ok(app
                    .store
                    .write(move |tx, out| {
                        hook.create(tx, out, &caller, actor, now, Bot { accounts: &accounts, hash: &hash })
                    })
                    .await?)
            })
            .await?;
            Ok(NewWebhook { webhook, post_url: Some(url), secret: None })
        }
        Wanted::Outgoing(hook) => {
            let hook = check(app, hook, runs_the_server).await?;
            let (app, secret, now) = (app.clone(), auth::signing_key()?, app.clock.now());
            let key = secret.clone();
            let webhook = auth::to_the_end(async move {
                let webhook = app.store.write(move |tx, out| hook.create(tx, out, &caller, actor, now, &key)).await?;
                app.senders.start(&app, webhook.id);
                Ok(webhook)
            })
            .await?;
            Ok(NewWebhook { webhook, post_url: None, secret: Some(secret) })
        }
    }
}

pub async fn list(app: &App, cx: &Cx, _: Nothing) -> Result<List<Webhook>, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let mut list = app.store.read(move |tx| webhooks::list(tx, &caller, now)).await?;
    let now = app.clock.now();
    for one in &mut list.items {
        one.last_hour = app.arrivals.last_hour((app.id, one.id), now);
    }
    Ok(list)
}

pub async fn delete(app: &App, cx: &Cx, input: DeleteWebhook, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, app, now) = (cx.caller()?.clone(), app.clone(), app.clock.now());
    auth::to_the_end(async move {
        let id = input.webhook_id;
        app.store.write(move |tx, out| webhooks::delete(tx, out, &caller, id, actor, now)).await?;
        app.senders.end(&app, id);
        Ok(Done {})
    })
    .await
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create(app: &App, cx: &Cx, input: CreateWebhook) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        match webhooks::wanted(input)? {
            Wanted::Incoming(hook) => Ok(app.store.read(move |tx| hook.ask_create(tx, &caller, now)).await?),
            Wanted::Outgoing(hook) => {
                let hook = check(app, hook, runs_the_server(app, cx).await?).await?;
                Ok(app.store.read(move |tx| hook.ask_create(tx, &caller, now)).await?)
            }
        }
    }

    /// Whether the person behind a session or a token is a server admin.
    async fn runs_the_server(app: &App, cx: &Cx) -> Result<bool, ApiError> {
        if let Some(me) = &cx.asks.account {
            return Ok(me.server_admin);
        }
        let me = cx.caller()?.id;
        let Some(uid) = app.store.read(move |tx| store::uid_of(tx, me)).await? else { return Ok(false) };
        Ok(app.accounts.read(move |tx| store::is_server_admin(tx, &uid)).await?)
    }

    pub async fn delete(app: &App, cx: &Cx, input: DeleteWebhook) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let asked = app.store.read(move |tx| webhooks::ask_delete(tx, &caller, input, now));
        Ok(asked.await?)
    }
}
