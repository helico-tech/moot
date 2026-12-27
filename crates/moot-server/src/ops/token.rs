use moot_api::{
    ApiError, CreateToken, Done, ErrorCode, List, ListTokens, May, NewToken, RevokeToken, Role, Time, Token, User,
    UserKind, UserRef,
};

use super::{ADMINS, Cx, invalid};
use crate::auth::Caller;
use crate::store::{self, Transaction, View};
use crate::{App, auth, text};

/// How many one person or bot can have.
const MOST: u32 = 50;
const DAY: i64 = 86_400_000;

/// With a name as it is kept, and with the days that one who may manage has.
fn cleaned(input: CreateToken) -> Result<CreateToken, ApiError> {
    let manage_days = match (input.may, input.manage_days) {
        (May::Manage, days) => Some(days.unwrap_or(7)),
        (_, Some(_)) => return Err(invalid("Only a token that may manage has days.").at("manage_days")),
        _ => None,
    };
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    Ok(CreateToken { name, manage_days, ..input })
}

fn until(input: &CreateToken, now: Time) -> Option<Time> {
    input.manage_days.map(|days| Time(now.0 + i64::from(days) * DAY))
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

pub async fn create(app: &App, cx: &Cx, input: CreateToken) -> Result<NewToken, ApiError> {
    let (caller, session) = (cx.caller()?.clone(), cx.account()?.clone());
    let input = cleaned(input)?;
    let secret = format!("moot_{}", auth::secret()?);
    let (hash, now) = (auth::hash(&secret), app.clock.now());
    let manage_until = until(&input, now);
    let made = app.store.write(move |tx, _| {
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
        store::token(tx, id, View { now, mine: None })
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
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let items = app.store.read(move |tx| {
        let of = whose(tx, &caller, input.user.as_ref(), now)?;
        store::tokens_of(tx, of, View { now, mine: caller.token() })
    });
    let items = items.await?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken) -> Result<Done, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    let revoked = app.store.write(move |tx, out| {
        let token = theirs(tx, &caller, &input, now)?;
        store::remove_token(tx, token.id)?;
        out.check.push(token.user_id);
        Ok(())
    });
    revoked.await?;
    Ok(Done {})
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;
    use crate::time;

    pub async fn create(app: &App, cx: &Cx, input: CreateToken) -> Result<Asked, ApiError> {
        let (caller, now, input) = (cx.caller()?.clone(), app.clock.now(), cleaned(input)?);
        let asked = app.store.read(move |tx| {
            let of = who_gets_one(tx, &caller, &input, now)?;
            let may = match (input.may, until(&input, now)) {
                (May::Read, _) => "may read".into(),
                (May::Manage, Some(at)) => format!("may manage until {}", time::day(at, now)),
                _ => "may write".into(),
            };
            let line = format!("{}, for @{}, {may}", text::quoted(&input.name), of.handle);
            Asked::new(CreateToken { user: Some(UserRef::Id(of.id)), ..input }, Some(vec![line]))
        });
        Ok(asked.await?)
    }

    pub async fn revoke(app: &App, cx: &Cx, input: RevokeToken) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let asked = app.store.read(move |tx| {
            let token = theirs(tx, &caller, &input, now)?;
            let of = store::user(tx, &UserRef::Id(token.user_id))?.handle;
            let used = token.last_used_at.map_or("never used".into(), |at| format!("last used {}", time::ago(at, now)));
            let line = format!("{}, of @{of}, {used}", text::quoted(&token.name));
            let own = token.current.then(|| "This is the one that you are using.".into());
            Asked::new(RevokeToken { token_id: Some(token.id), ..input }, Some([line].into_iter().chain(own).collect()))
        });
        Ok(asked.await?)
    }
}

/// The token that somebody may take away: without an id the one that they ask with.
fn theirs(tx: &Transaction, caller: &Caller, input: &RevokeToken, now: Time) -> store::Result<Token> {
    let id = input.token_id.or(caller.token());
    let id = id.ok_or_else(|| invalid("token_id is missing. It is a whole number.").at("token_id"))?;
    let token = store::token(tx, id, View { now, mine: caller.token() })?;
    whose(tx, caller, Some(&UserRef::Id(token.user_id)), now).map_err(|e| match e {
        store::Error::Api(e) if e.code == ErrorCode::Forbidden => store::no_token(),
        e => e,
    })?;
    Ok(token)
}

/// Whose tokens somebody may make, see and take away: their own, and for an admin also those of a bot. Nobody those of another
/// person: they are as good as that person.
fn whose(tx: &Transaction, caller: &Caller, user: Option<&UserRef>, now: Time) -> store::Result<i64> {
    let caller = store::rights(tx, caller, now)?;
    let Some(user) = user else { return Ok(caller.id) };
    let of = store::user(tx, user)?;
    match of.kind {
        _ if of.id == caller.id => Ok(of.id),
        UserKind::Bot if caller.role != Role::Member => Ok(of.id),
        UserKind::Bot => Err(caller.refusal(ADMINS).into()),
        UserKind::Human => {
            let text = "Only they can do this: a token acts as its person.";
            Err(ApiError::new(ErrorCode::Forbidden, text).into())
        }
    }
}
