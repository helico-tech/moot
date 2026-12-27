use moot_api::{ApiError, Done, KeepPush, Nothing, PushKey, UnsubscribePush};

use super::Cx;
use crate::auth::Key;
use crate::store::{self, Subscription};
use crate::{App, push};

pub async fn key(app: &App, _: &Cx, _: Nothing) -> Result<PushKey, ApiError> {
    let private = app.store.read(store::push_key).await?;
    Ok(PushKey { key: push::public_key(private.as_deref())? })
}

/// Only the browser itself can ask its push service, on the page that says so.
pub async fn subscribe(app: &App, cx: &Cx, _: Nothing) -> Result<Done, ApiError> {
    super::people_only(app, cx.caller()?.id).await?;
    Err(cx.in_the_web_app(&format!("/{}/settings/notifications", app.address)))
}

pub async fn keep(app: &App, cx: &Cx, input: KeepPush) -> Result<Done, ApiError> {
    let me = cx.caller()?;
    let Key::Session(session_id) = me.key else { return Err(super::browsers_only()) };
    let KeepPush { endpoint, p256dh, auth } = input;
    let new = Subscription { user_id: me.id, session_id, endpoint, p256dh, auth };
    push::check(&new)?;
    let now = app.clock.now();
    app.store.write(move |tx, _| store::add_subscription(tx, &new, now)).await?;
    Ok(Done {})
}

pub async fn unsubscribe(app: &App, cx: &Cx, input: UnsubscribePush) -> Result<Done, ApiError> {
    let me = cx.caller()?.id;
    let remove = move |tx: &store::Transaction, _: &mut store::Out| match &input.endpoint {
        Some(endpoint) => store::remove_subscription(tx, me, endpoint),
        None => store::remove_subscriptions_of(tx, me),
    };
    app.store.write(remove).await?;
    Ok(Done {})
}
