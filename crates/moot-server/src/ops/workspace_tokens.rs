//! The tokens a workspace member can see and take away.
use crate::access::ADMINS;
use crate::identity::Caller;
use crate::preview::Asked;
use crate::store::{self, Actor, Out, Transaction, View};
use crate::tokens::{lines, which_one};
use moot_api::{ApiError, Done, ErrorCode, List, ListTokens, RevokeToken, Role, Time, Token, UserKind, UserRef};

/// How many one person or bot can have. The list always fits on one page.
pub const MOST: u32 = 50;

pub fn list(tx: &Transaction, caller: &Caller, input: ListTokens, now: Time) -> store::Result<(i64, List<Token>)> {
    let of = whose(tx, caller, input.user.as_ref(), now)?;
    let items = store::tokens_of(tx, of, View { now, mine: caller.token() })?;
    Ok((of, List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items }))
}

/// The two ids resolved by the authorized preview, never by the client.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub struct Target {
    pub token: i64,
    pub user: i64,
}

pub fn ask_revoke(tx: &Transaction, caller: &Caller, input: RevokeToken, now: Time) -> store::Result<(Asked, Target)> {
    let token = theirs(tx, caller, &input, now)?;
    let of = store::user(tx, &UserRef::Id(token.user_id))?.handle;
    let lines = lines(&token.name, &of, token.last_used_at, token.current, now);
    // The displayed age can change without a use, or stay the same after one.
    let used = token.last_used_at.map(|at| at.0.to_string()).unwrap_or_default();
    let asked = Asked::new(RevokeToken { token_id: Some(token.id), ..input }, Some(lines))?.fixed(vec![
        token.name,
        of,
        used,
        token.current.to_string(),
    ]);
    Ok((asked, Target { token: token.id, user: token.user_id }))
}

pub fn revoke(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: RevokeToken,
    actor: Actor,
    now: Time,
) -> store::Result<Done> {
    let token = theirs(tx, caller, &input, now)?;
    store::remove_token(tx, token.id)?;
    out.note(actor.on("token", token.id).of(token.user_id));
    out.check.push(token.user_id);
    Ok(Done {})
}

/// The token that somebody may take away: without an id the one that they ask with.
fn theirs(tx: &Transaction, caller: &Caller, input: &RevokeToken, now: Time) -> store::Result<Token> {
    let id = input.token_id.or(caller.token());
    let id = id.ok_or_else(which_one)?;
    let token = store::token(tx, id, View { now, mine: caller.token() })?;
    whose(tx, caller, Some(&UserRef::Id(token.user_id)), now).map_err(|e| match e {
        store::Error::Api(e) if e.code == ErrorCode::Forbidden => store::no_token(),
        e => e,
    })?;
    Ok(token)
}

/// Whose tokens somebody may make, see and take away: their own, and for an admin also those of a bot. Nobody those of another
/// person: they are as good as that person.
pub(crate) fn whose(tx: &Transaction, caller: &Caller, user: Option<&UserRef>, now: Time) -> store::Result<i64> {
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
