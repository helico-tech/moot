use moot_api::{ApiError, CreateToken, Done, List, ListTokens, NewToken, RevokeToken, Token};

use super::Cx;
use crate::{App, auth, store, workspace_tokens};

pub async fn create(app: &App, cx: &Cx, input: CreateToken, actor: store::Actor) -> Result<NewToken, ApiError> {
    let (caller, session) = (cx.caller()?.clone(), cx.account()?.clone());
    let (secret, hash) = workspace_tokens::secret()?;
    let now = app.clock.now();
    let made = app.store.write(move |tx, out| workspace_tokens::create(tx, out, &caller, input, actor, now, &hash));
    let token = made.await?;
    // The session is in the other database. When it ended while this one was written, the token would be a way to stay.
    let still = app.accounts.read(move |tx| auth::still_there(tx, &session, now)).await;
    if let Err(e) = still {
        let id = token.id;
        app.store.write(move |tx, _| store::undo_new_token(tx, id)).await?;
        return Err(e.into());
    }
    Ok(NewToken { token, secret })
}

pub async fn list(app: &App, cx: &Cx, input: ListTokens) -> Result<List<Token>, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let (_, mut list) = app.store.read(move |tx| workspace_tokens::list(tx, &caller, input, now)).await?;
    for token in &mut list.items {
        token.last_hour = app.calls.last_hour((app.id, token.id), now);
    }
    Ok(list)
}

pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    Ok(app.store.write(move |tx, out| workspace_tokens::revoke(tx, out, &caller, input, actor, now)).await?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create(app: &App, cx: &Cx, input: CreateToken) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        Ok(app.store.read(move |tx| workspace_tokens::ask_create(tx, &caller, input, now)).await?)
    }

    pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let (asked, _) = app.store.read(move |tx| workspace_tokens::ask_revoke(tx, &caller, input, now)).await?;
        Ok(asked)
    }
}
