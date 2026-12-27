use moot_api::{ApiError, Nothing, PushKey, SubscribePush, UnsubscribePush};

use super::Cx;
use crate::auth::Key;
use crate::store::{self, Subscription};
use crate::{App, push};

pub async fn key(app: &App, _: &Cx, _: Nothing) -> Result<PushKey, ApiError> {
    let private = app.store.read(store::push_key).await?;
    Ok(PushKey { key: push::public_key(private.as_deref())? })
}

pub async fn subscribe(app: &App, cx: &Cx, input: SubscribePush) -> Result<Nothing, ApiError> {
    let me = cx.with_a_session()?;
    let Key::Session(session_id) = me.key else { return Err(super::browsers_only()) };
    let SubscribePush { endpoint, p256dh, auth } = input;
    let new = Subscription { user_id: me.id, session_id, endpoint, p256dh, auth };
    push::check(&new)?;
    let now = app.clock.now();
    app.store.write(move |tx, _| store::add_subscription(tx, &new, now)).await?;
    Ok(Nothing {})
}

pub async fn unsubscribe(app: &App, cx: &Cx, input: UnsubscribePush) -> Result<Nothing, ApiError> {
    let me = cx.caller()?.id;
    app.store.write(move |tx, _| store::remove_subscription(tx, me, &input.endpoint)).await?;
    Ok(Nothing {})
}
