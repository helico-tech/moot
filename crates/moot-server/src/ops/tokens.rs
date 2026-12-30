//! Rules for tokens in either scope, and transactions for the tokens of an account.
use crate::identity::{self, SignedIn};
use crate::input::invalid;
use crate::preview::Asked;
use crate::store::{self, Out, Transaction, View};
use crate::{secrets, text, time};
use moot_api::{
    Account, AccountToken, ApiError, CreateAccountToken, Done, ErrorCode, List, May, NewAccountToken,
    RevokeAccountToken, Time,
};

const MOST_TOKENS: u32 = 10;

/// For how many days one may manage. Nothing for one that may not.
fn days(may: May, typed: Option<u32>) -> Result<Option<u32>, ApiError> {
    match (may, typed) {
        (May::Manage, days) => Ok(Some(days.unwrap_or(7))),
        (_, Some(_)) => Err(invalid("Only a token that may manage has days.").at("manage_days")),
        _ => Ok(None),
    }
}

/// With a name as it is kept, and with the days that one who may manage has.
pub(crate) fn details(name: &str, may: May, manage_days: Option<u32>) -> Result<(String, Option<u32>), ApiError> {
    let manage_days = days(may, manage_days)?;
    let name = text::name(name).map_err(|e| e.at("name"))?;
    Ok((name, manage_days))
}

pub(crate) fn until(manage_days: Option<u32>, now: Time) -> Option<Time> {
    manage_days.map(|days| Time(now.0 + i64::from(days) * time::DAY))
}

/// For whoever is asked about a new one: contract.md, section 1, "Asking first".
pub(crate) fn creation_line(name: &str, of: &str, may: May, manage_days: Option<u32>, now: Time) -> String {
    let may: String = match (may, until(manage_days, now)) {
        (May::Read, _) => "may read".into(),
        (May::Manage, Some(at)) => format!("may manage until {}", time::day(at, now)),
        _ => "may write".into(),
    };
    format!("{}, for @{of}, {may}", text::quoted(name))
}

/// And about one that would end: its name, whose it is, and when it was last used.
pub(crate) fn lines(name: &str, of: &str, last_used_at: Option<Time>, current: bool, now: Time) -> Vec<String> {
    let used = last_used_at.map_or("never used".into(), |at| format!("last used {}", time::ago(at, now)));
    let own = current.then(|| "This is the one that you are using.".into());
    [format!("{}, of @{of}, {used}", text::quoted(name))].into_iter().chain(own).collect()
}

/// Whoever is in a browser asks with none.
pub(crate) fn which_one() -> ApiError {
    invalid("token_id is missing. It is a whole number.").at("token_id")
}

fn cleaned(input: CreateAccountToken) -> Result<CreateAccountToken, ApiError> {
    let (name, manage_days) = details(&input.name, input.may, input.manage_days)?;
    Ok(CreateAccountToken { name, manage_days, ..input })
}

/// Whose it is, when they can have one more.
fn has_room(tx: &Transaction, me: &SignedIn, now: Time) -> store::Result<Account> {
    identity::still_there(tx, me, now)?;
    if store::account_tokens(tx, me.id, View { now, mine: None })?.len() >= MOST_TOKENS as usize {
        let text = format!("There are already {MOST_TOKENS} tokens. Revoke one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    store::account(tx, me.id)
}

pub fn ask_create(tx: &Transaction, me: &SignedIn, input: CreateAccountToken, now: Time) -> store::Result<Asked> {
    let input = cleaned(input)?;
    let of = has_room(tx, me, now)?.handle;
    let line = creation_line(&input.name, &of, input.may, input.manage_days, now);
    Asked::new(input, Some(vec![line]))
}

pub fn create_account_token(
    me: SignedIn,
    input: CreateAccountToken,
    now: Time,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<NewAccountToken> + use<>, ApiError> {
    let input = cleaned(input)?;
    let secret = format!("{}{}", identity::SERVER_TOKEN, secrets::secret()?);
    let hash = secrets::hash(&secret);
    Ok(move |tx: &Transaction, _: &mut Out| {
        has_room(tx, &me, now)?;
        let manage_until = until(input.manage_days, now);
        let new =
            store::NewAccountToken { account_id: me.id, name: &input.name, hash: &hash, may: input.may, manage_until };
        let id = store::add_account_token(tx, &new, now)?;
        let token = store::account_token(tx, me.id, id, View { now, mine: None })?;
        Ok(NewAccountToken { token, secret })
    })
}

pub fn list_account_tokens(tx: &Transaction, me: &SignedIn, now: Time) -> store::Result<List<AccountToken>> {
    identity::still_there(tx, me, now)?;
    let items = store::account_tokens(tx, me.id, View { now, mine: id_of(me) })?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST_TOKENS, truncated: false, next_cursor: None, items })
}

/// Of the token that somebody came with.
fn id_of(me: &SignedIn) -> Option<i64> {
    me.token().map(|key| key.id)
}

/// The token that somebody means: without an id the one that they ask with.
fn own_token(tx: &Transaction, me: &SignedIn, input: &RevokeAccountToken, now: Time) -> store::Result<AccountToken> {
    identity::still_there(tx, me, now)?;
    let mine = id_of(me);
    let id = input.token_id.or(mine).ok_or_else(which_one)?;
    store::account_token(tx, me.id, id, View { now, mine })
}

pub fn ask_revoke(tx: &Transaction, me: &SignedIn, input: RevokeAccountToken, now: Time) -> store::Result<Asked> {
    let found = own_token(tx, me, &input, now)?;
    let of = store::account(tx, me.id)?.handle;
    let lines = lines(&found.name, &of, found.last_used_at, found.current, now);
    Asked::new(RevokeAccountToken { token_id: Some(found.id), ..input }, Some(lines))
}

pub fn revoke_account_token(
    tx: &Transaction,
    me: &SignedIn,
    input: RevokeAccountToken,
    now: Time,
) -> store::Result<Done> {
    store::remove_account_token(tx, own_token(tx, me, &input, now)?.id)?;
    Ok(Done {})
}
