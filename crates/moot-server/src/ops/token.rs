use moot_api::{
    ApiError, CreateToken, ErrorCode, List, ListTokens, NewToken, Nothing, RevokeToken, Role, Token, UserKind, UserRef,
};

use super::{Cx, invalid};
use crate::store::{self, Transaction};
use crate::{App, auth, text};

/// How many one person or bot can have.
const MOST: u32 = 50;

pub async fn create(app: &App, cx: &Cx, input: CreateToken) -> Result<NewToken, ApiError> {
    let me = cx.with_a_session()?.id;
    let session = auth::fresh(app, cx).await?.clone();
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let secret = format!("moot_{}", auth::secret()?);
    let (hash, now) = (auth::hash(&secret), app.clock.now());
    let made = app.store.write(move |tx, _| {
        let of = whose(tx, me, input.user.as_ref())?;
        let conflict = |text: String| Err(ApiError::new(ErrorCode::Conflict, text).into());
        if store::is_deactivated(tx, of)? {
            return conflict(format!("{} is deactivated.", store::user(tx, &UserRef::Id(of))?.name));
        }
        if store::is_bot_of_webhook(tx, of)? {
            return Err(invalid("A webhook’s bot has no tokens.").at("user").into());
        }
        if store::tokens_of(tx, of)?.len() >= MOST as usize {
            return conflict(format!("There are already {MOST} tokens. Revoke one first."));
        }
        let id = store::add_token(tx, of, &name, &hash, me, now)?;
        store::token(tx, id)
    });
    let token = made.await?;
    // The session is in the other database. When it ended while this one was written, the token would be a way to stay.
    let still = app.accounts.read(move |tx| auth::still_there(tx, &session, now)).await;
    if let Err(e) = still {
        let id = token.id;
        app.store.write(move |tx, _| store::remove_token(tx, id)).await?;
        return Err(e.into());
    }
    Ok(NewToken { token, secret })
}

pub async fn list(app: &App, cx: &Cx, input: ListTokens) -> Result<List<Token>, ApiError> {
    let me = cx.caller()?.id;
    let items = app.store.read(move |tx| {
        let of = whose(tx, me, input.user.as_ref())?;
        store::tokens_of(tx, of)
    });
    let items = items.await?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken) -> Result<Nothing, ApiError> {
    let me = cx.caller()?.id;
    let revoked = app.store.write(move |tx, out| {
        let token = store::token(tx, input.token_id)?;
        whose(tx, me, Some(&UserRef::Id(token.user_id))).map_err(|e| match e {
            store::Error::Api(e) if e.code == ErrorCode::Forbidden => store::no_token(),
            e => e,
        })?;
        store::remove_token(tx, token.id)?;
        out.check.push(token.user_id);
        Ok(())
    });
    revoked.await?;
    Ok(Nothing {})
}

/// Whose tokens somebody may make, see and take away: their own, and for an admin also those of a bot. Nobody those of another
/// person: they are as good as that person.
fn whose(tx: &Transaction, me: i64, user: Option<&UserRef>) -> store::Result<i64> {
    let caller = store::user(tx, &UserRef::Id(me))?;
    // Since they were let in.
    if caller.deactivated_at.is_some() {
        return Err(auth::no_workspace().into());
    }
    let Some(user) = user else { return Ok(me) };
    let of = store::user(tx, user)?;
    let refusal = match of.kind {
        _ if of.id == me => return Ok(me),
        UserKind::Bot if caller.role != Role::Member => return Ok(of.id),
        UserKind::Bot => "Only an admin can do this.",
        UserKind::Human => "Only they can do this: a token acts as its person.",
    };
    Err(ApiError::new(ErrorCode::Forbidden, refusal).into())
}
