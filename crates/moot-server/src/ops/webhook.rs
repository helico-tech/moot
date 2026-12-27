use moot_api::{
    ApiError, ChannelRef, CreateWebhook, DeleteWebhook, Done, ErrorCode, EventBody, List, NewWebhook, Nothing, Role,
    Time, UserRef, Webhook, WebhookKind,
};
use reqwest::Url;

use super::{ADMINS, Cx, channel, invalid};
use crate::auth::Caller;
use crate::store::{self, Handles, NewUser, Sent, Transaction, Way};
use crate::{App, auth, hooks, text};

/// How many a workspace can have.
const MOST: u32 = 50;

pub async fn create(app: &App, cx: &Cx, input: CreateWebhook) -> Result<NewWebhook, ApiError> {
    let caller = cx.caller()?.clone();
    let runs_the_server = cx.account()?.server_admin;
    let name = input.name.map(|name| text::name(&name)).transpose().map_err(|e| e.at("name"))?;
    match input.kind {
        WebhookKind::Incoming => {
            if input.url.is_some() {
                return Err(invalid("Only an outgoing webhook takes an address.").at("url"));
            }
            let name = name.ok_or_else(|| invalid("Enter a name.").at("name"))?;
            let channel = input.channel.ok_or_else(|| invalid("Pick a channel.").at("channel"))?;
            incoming(app, cx, caller, name, channel).await
        }
        WebhookKind::Outgoing => {
            if input.channel.is_some() {
                return Err(invalid("Only an incoming webhook has a channel.").at("channel"));
            }
            let (url, host) = address(input.url.as_deref().unwrap_or_default()).map_err(|e| e.at("url"))?;
            hooks::check(app, &url, runs_the_server).await.map_err(|e| e.at("url"))?;
            outgoing(app, caller, name.unwrap_or(host), url.into()).await
        }
    }
}

async fn incoming(
    app: &App,
    cx: &Cx,
    caller: Caller,
    name: String,
    channel: ChannelRef,
) -> Result<NewWebhook, ApiError> {
    let address = cx.browser.address.as_deref();
    let address = address.ok_or_else(|| invalid("This request doesn’t say at which address people open moot."))?;
    let token = auth::secret()?;
    let url = format!("{address}/{}/hooks/{token}", app.address);
    let (app, hash, now) = (app.clone(), auth::hash(&token), app.clock.now());
    let webhook = auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile: the bot gets none of those, also not of somebody who is not in here.
        let _turn = app.turn.clone().lock_owned().await;
        let accounts = app.accounts.read(store::handles).await?;
        let webhook = app.store.write(move |tx, out| {
            let me = may(tx, &caller, now)?;
            let (channel, _) = channel::named(tx, &channel, me)?;
            channel::can_write(tx, channel.id, me)?;
            room(tx)?;
            let handle = free_handle(tx, &accounts, &name)?;
            let bot = NewUser { account: None, handle: &handle, name: &name, role: Role::Member };
            let bot = store::add_user(tx, &bot, now)?;
            out.events.push(Sent::to_everyone(EventBody::UserCreated { user: store::user(tx, &UserRef::Id(bot))? }));
            channel::enter(tx, out, channel.id, bot, me, now)?;
            store::add_webhook(tx, &name, Way::Incoming { channel_id: channel.id, user_id: bot, hash: &hash }, me, now)
        });
        Ok(webhook.await?)
    });
    Ok(NewWebhook { webhook: webhook.await?, post_url: Some(url), secret: None })
}

async fn outgoing(app: &App, caller: Caller, name: String, url: String) -> Result<NewWebhook, ApiError> {
    let (app, secret, now) = (app.clone(), auth::signing_key()?, app.clock.now());
    let key = secret.clone();
    let webhook = auth::to_the_end(async move {
        let webhook = app.store.write(move |tx, _| {
            let me = may(tx, &caller, now)?;
            room(tx)?;
            store::add_webhook(tx, &name, Way::Outgoing { url: &url, secret: &key }, me, now)
        });
        let webhook = webhook.await?;
        app.senders.start(&app, webhook.id);
        Ok(webhook)
    });
    Ok(NewWebhook { webhook: webhook.await?, post_url: None, secret: Some(secret) })
}

pub async fn list(app: &App, _: &Cx, _: Nothing) -> Result<List<Webhook>, ApiError> {
    let items = app.store.read(store::webhooks).await?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn delete(app: &App, cx: &Cx, input: DeleteWebhook) -> Result<Done, ApiError> {
    let (caller, app, now) = (cx.caller()?.clone(), app.clone(), app.clock.now());
    auth::to_the_end(async move {
        let id = input.webhook_id;
        let deleted = app.store.write(move |tx, out| {
            may(tx, &caller, now)?;
            let webhook = store::webhook(tx, id)?;
            store::remove_webhook(tx, id)?;
            let Some(bot) = webhook.user_id else { return Ok(()) };
            store::leave_channels(tx, bot)?;
            if !store::is_deactivated(tx, bot)? {
                store::deactivate(tx, bot, now)?;
                let user = store::user(tx, &UserRef::Id(bot))?;
                out.events.push(Sent::to_everyone(EventBody::UserDeactivated { user }));
            }
            Ok(())
        });
        deleted.await?;
        app.senders.end(&app, id);
        Ok(Done {})
    })
    .await
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn delete(app: &App, cx: &Cx, input: DeleteWebhook) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let asked = app.store.read(move |tx| {
            let me = may(tx, &caller, now)?;
            let webhook = store::webhook(tx, input.webhook_id)?;
            let goes = match (webhook.channel_id, webhook.host) {
                // An admin sees no more of a private channel than anybody else.
                (Some(channel), _) if !store::can_read(tx, channel, me)? => "into a private channel".into(),
                (Some(channel), _) => format!("into {}", channel::called(tx, channel)?),
                (None, host) => format!("to {}", host.unwrap_or_default()),
            };
            let line = format!("{}, {goes}", text::quoted(&webhook.name));
            Asked::new(input, Some(vec![line]))
        });
        Ok(asked.await?)
    }
}

/// The id of whoever asks, when they are still an admin: that can have changed since they were let in.
fn may(tx: &Transaction, caller: &Caller, now: Time) -> store::Result<i64> {
    let caller = store::rights(tx, caller, now)?;
    if caller.role == Role::Member { Err(caller.refusal(ADMINS).into()) } else { Ok(caller.id) }
}

fn room(tx: &Transaction) -> store::Result<()> {
    if store::webhooks(tx)?.len() >= MOST as usize {
        let text = format!("There are already {MOST} webhooks. Delete one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

/// The handle for a bot that is called so, one that nobody here and no account has.
fn free_handle(tx: &Transaction, accounts: &Handles, name: &str) -> store::Result<String> {
    let wanted = text::handle_of(name);
    let (mut handle, mut n) = (wanted.clone(), 1);
    // Fails for a word that means everybody.
    while text::handle(&handle).is_err()
        || accounts.values().any(|taken| *taken == handle)
        || store::is_handle_taken(tx, &handle, None)?
    {
        n += 1;
        handle = text::numbered(&wanted, n);
    }
    Ok(handle)
}

/// Where events go, as a browser would write it, and its host.
fn address(typed: &str) -> Result<(Url, String), ApiError> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(invalid("Enter an address."));
    }
    let wrong = || invalid("Enter an address that starts with https:// or http://.");
    let url = Url::parse(typed).ok().filter(|url| matches!(url.scheme(), "https" | "http"));
    let url = url.ok_or_else(wrong)?;
    if url.as_str().len() > LONGEST {
        return Err(invalid(format!("Use at most {LONGEST} characters.")));
    }
    let host = url.host_str().ok_or_else(wrong)?.chars().take(80).collect();
    Ok((url, host))
}

/// Of an address.
const LONGEST: usize = 2000;
