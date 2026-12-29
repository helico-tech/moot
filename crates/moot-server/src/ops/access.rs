//! Role and token checks, after the host has identified the caller.
use crate::identity::{Asks, SignedIn, browsers_only};
use crate::row::Row;
use moot_api::{ApiError, ErrorCode, May, Right, Role, Who};
use serde_json::Value;

pub(crate) const ADMINS: &str = "Only an admin can do this.";

pub fn people_only(tx: &crate::store::Transaction, user: i64) -> crate::store::Result<()> {
    let user = crate::store::user(tx, &moot_api::UserRef::Id(user))?;
    if user.kind == moot_api::UserKind::Bot {
        return Err(ApiError::new(ErrorCode::Forbidden, "Only a person can do this.").into());
    }
    Ok(())
}

pub fn admit(cx: &Asks, who: Who) -> Result<(), ApiError> {
    let forbidden = |text| Err(ApiError::new(ErrorCode::Forbidden, text));
    match who {
        Who::Anyone => Ok(()),
        Who::Account => cx.account().map(drop),
        Who::ServerAdmin if !cx.account()?.server_admin => forbidden("Only a server admin can do this."),
        Who::ServerAdmin => Ok(()),
        Who::Member => cx.caller().map(drop),
        // The person: whether their key may do it comes after that.
        Who::Admin if cx.caller()?.person == Role::Member => forbidden(ADMINS),
        Who::Admin => Ok(()),
    }
}

/// Whether what they came with may do this: contract.md, section 1, "What a token may do".
pub fn key_opens(cx: &Asks, op: &Row, input: Option<&Value>) -> Result<(), ApiError> {
    let of_the_server = cx.account.as_ref().and_then(SignedIn::token);
    let of_a_workspace = cx.caller.as_ref().and_then(|caller| Some((caller, caller.token()?)));
    let (may, mine, ends) = match (of_the_server, of_a_workspace) {
        // What a page of the server and its browser say to each other is nothing for a program.
        (Some(_), _) if op.right.is_none() => return Err(browsers_only()),
        (Some(key), _) => (key.may, key.id, "account.revoke_token"),
        (None, Some((caller, _))) if caller.is_bot && op.needs_a_person() => {
            return Err(ApiError::new(ErrorCode::Forbidden, "A bot cannot do this."));
        }
        (None, Some((caller, mine))) => (caller.may, mine, "token.revoke"),
        (None, None) => return Ok(()),
    };
    let least = match op.right {
        Some(Right::Read) => May::Read,
        // A step too: `presence.set` shows its person to others, and keeps their phone silent.
        None | Some(Right::Write) => May::Write,
        Some(Right::Manage | Right::Passkey | Right::Browser) => May::Manage,
    };
    // Every token may end itself, so signing out always works.
    let named = input.map(|input| &input["token_id"]);
    let ends_itself = op.id == ends && named.is_some_and(|id| id.is_null() || id.as_i64() == Some(mine));
    match (of_the_server, of_a_workspace) {
        _ if may >= least || ends_itself => Ok(()),
        (Some(key), _) => Err(key.may_not()),
        (None, Some((caller, _))) => Err(caller.token_may_not()),
        (None, None) => Ok(()),
    }
}
