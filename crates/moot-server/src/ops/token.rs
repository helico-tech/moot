use moot_api::{
    ApiError, CreateToken, Done, ErrorCode, List, ListTokens, May, NewToken, RevokeToken, Time, Token, User, UserKind,
    UserRef,
};

use super::{Cx, invalid};
use crate::auth::Caller;
use crate::store::{self, Transaction, View};
pub(super) use crate::tokens::{lines, which_one};
use crate::workspace_tokens::{self, whose};
use crate::{App, auth, text, time};

/// How many one person or bot can have.
const MOST: u32 = 50;
const DAY: i64 = 86_400_000;

/// For how many days one may manage. Nothing for one that may not.
pub fn days(may: May, typed: Option<u32>) -> Result<Option<u32>, ApiError> {
    match (may, typed) {
        (May::Manage, days) => Ok(Some(days.unwrap_or(7))),
        (_, Some(_)) => Err(invalid("Only a token that may manage has days.").at("manage_days")),
        _ => Ok(None),
    }
}

/// With a name as it is kept, and with the days that one who may manage has.
fn cleaned(input: CreateToken) -> Result<CreateToken, ApiError> {
    let manage_days = days(input.may, input.manage_days)?;
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    Ok(CreateToken { name, manage_days, ..input })
}

pub fn until(manage_days: Option<u32>, now: Time) -> Option<Time> {
    manage_days.map(|days| Time(now.0 + i64::from(days) * DAY))
}

/// For whoever is asked about a new one: contract.md, section 1, "Asking first".
pub fn what_it_may(may: May, manage_days: Option<u32>, now: Time) -> String {
    match (may, until(manage_days, now)) {
        (May::Read, _) => "may read".into(),
        (May::Manage, Some(at)) => format!("may manage until {}", time::day(at, now)),
        _ => "may write".into(),
    }
}

/// Whom a new token would act as, when it can be made.
fn who_gets_one(tx: &Transaction, caller: &Caller, input: &CreateToken, now: Time) -> store::Result<User> {
    let of = store::user(tx, &UserRef::Id(whose(tx, caller, input.user.as_ref(), now)?))?;
    if input.may == May::Manage && of.kind == UserKind::Bot {
        return Err(invalid("A bot’s token can read or write.").at("may").into());
    }
    let conflict = |text: String| Err(ApiError::new(ErrorCode::Conflict, text).into());
    if of.deactivated_at.is_some() {
        return conflict(format!("{} is deactivated.", of.name));
    }
    if store::is_bot_of_webhook(tx, of.id)? {
        return Err(invalid("A webhook’s bot has no tokens.").at("user").into());
    }
    if store::tokens_of(tx, of.id, View { now, mine: None })?.len() >= MOST as usize {
        return conflict(format!("There are already {MOST} tokens. Revoke one first."));
    }
    Ok(of)
}

pub async fn create(app: &App, cx: &Cx, input: CreateToken, actor: store::Actor) -> Result<NewToken, ApiError> {
    let (caller, session) = (cx.caller()?.clone(), cx.account()?.clone());
    let input = cleaned(input)?;
    let secret = format!("moot_{}", auth::secret()?);
    let (hash, now) = (auth::hash(&secret), app.clock.now());
    let manage_until = until(input.manage_days, now);
    let made = app.store.write(move |tx, out| {
        let of = who_gets_one(tx, &caller, &input, now)?.id;
        let new = store::NewToken {
            user_id: of,
            name: &input.name,
            hash: &hash,
            may: input.may,
            manage_until,
            created_by: caller.id,
        };
        let id = store::add_token(tx, &new, now)?;
        out.note(actor.on("token", id).of(of));
        store::token(tx, id, View { now, mine: None })
    });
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
    let items = app.store.read(move |tx| {
        let of = whose(tx, &caller, input.user.as_ref(), now)?;
        store::tokens_of(tx, of, View { now, mine: caller.token() })
    });
    let mut items = items.await?;
    for token in &mut items {
        token.last_hour = app.calls.last_hour((app.id, token.id), now);
    }
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken, actor: store::Actor) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    Ok(app.store.write(move |tx, out| workspace_tokens::revoke(tx, out, &caller, input, actor, now)).await?)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create(app: &App, cx: &Cx, input: CreateToken) -> Result<Asked, ApiError> {
        let (caller, now, input) = (cx.caller()?.clone(), app.clock.now(), cleaned(input)?);
        let asked = app.store.read(move |tx| {
            let of = who_gets_one(tx, &caller, &input, now)?;
            let may = what_it_may(input.may, input.manage_days, now);
            let line = format!("{}, for @{}, {may}", text::quoted(&input.name), of.handle);
            Asked::new(CreateToken { user: Some(UserRef::Id(of.id)), ..input }, Some(vec![line]))
        });
        Ok(asked.await?)
    }

    pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let (asked, _) = app.store.read(move |tx| workspace_tokens::ask_revoke(tx, &caller, input, now)).await?;
        Ok(asked)
    }
}
