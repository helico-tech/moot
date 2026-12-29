use moot_api::{ApiError, Done, KeepPush, Nothing, OnlyQuestion, PushKey, UnsubscribePush};

use super::Cx;
use super::allow::{did, going};
use crate::auth::Key;
use crate::store::{self, Subscription};
use crate::{App, push, push_protocol};

pub async fn key(app: &App, _: &Cx, _: Nothing) -> Result<PushKey, ApiError> {
    let private = app.store.read(store::push_key).await?;
    Ok(push_protocol::public_key(private.as_deref()).map_err(|why| store::Error::Other(why.into()))?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    /// Only the browser itself can ask its push service. The one that says yes is the one that gets them.
    pub async fn subscribe(_: &App, _: &Cx, input: OnlyQuestion) -> Result<Asked, ApiError> {
        Ok(Asked::new(input, Some(vec!["To the browser in which you say yes.".into()]))?)
    }
}

pub async fn keep(app: &App, cx: &Cx, input: KeepPush) -> Result<Done, ApiError> {
    let me = cx.caller()?;
    let Key::Session(session_id) = me.key else { return Err(super::browsers_only()) };
    let KeepPush { endpoint, p256dh, auth, secret } = input;
    let question = secret.map(|secret| going(app, Some(app), cx, &secret, "push.subscribe")).transpose()?;
    let new = Subscription { user_id: me.id, session_id, endpoint, p256dh, auth };
    push_protocol::check(&new)?;
    let now = app.clock.now();
    let ended = app.store.write(move |tx, _| store::add_subscription(tx, &new, now)).await?;
    for _ in 0..ended {
        push::too_many(app, me.id);
    }
    if let Some(question) = question {
        did(app, &question, Done {});
    }
    Ok(Done {})
}

pub async fn unsubscribe(app: &App, cx: &Cx, input: UnsubscribePush) -> Result<Done, ApiError> {
    let me = cx.caller()?.id;
    Ok(app.store.write(move |tx, _| push_protocol::unsubscribe(tx, me, input)).await?)
}
