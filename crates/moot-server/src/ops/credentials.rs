//! The same ways in and freshness checks on both hosts. A session is not a permanent approval.
use crate::identity::{OpenSession, ProviderIdentity, SignedIn, With, still_there};
use crate::oidc::Why;
use crate::passkeys::{ConnectionGeneration, New, Site};
use crate::preview::Asked;
use crate::session::{Opening, has_passkey};
use crate::store::{self, Out, Transaction};
use crate::{directory, secrets, text};
use moot_api::{
    Account, ApiError, CreatePasskey, DeletePasskey, Done, ErrorCode, List, MakeSignInLink, OnlyQuestion, Passkey,
    Prove, RevokeSession, SignInLink, Time,
};

const MOST: u32 = 20;

pub fn no_provider() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "This server has no login provider.")
}

/// A connection with a previous issuer does not prevent connecting with the current one.
pub fn not_connected(tx: &Transaction, account: i64, issuer: &str) -> store::Result<()> {
    if store::connected_to(tx, account)?.as_deref() == Some(issuer) {
        return Err(ApiError::new(ErrorCode::Conflict, "Your account is connected already.").into());
    }
    Ok(())
}

pub fn ask_connect(
    tx: &Transaction,
    account: i64,
    issuer: &str,
    name: &str,
    input: OnlyQuestion,
) -> store::Result<Asked> {
    not_connected(tx, account, issuer)?;
    Asked::new(input, Some(vec![name.to_owned()]))
}

/// Check under the same writer that invalidates outstanding attempts on disconnect.
pub fn connect(
    tx: &Transaction,
    me: &SignedIn,
    who: &ProviderIdentity,
    generation: &ConnectionGeneration,
    now: Time,
) -> store::Result<Result<(), Why>> {
    if !generation.current() {
        return Ok(Err(Why::Late));
    }
    still_there(tx, me, now)?;
    if store::account_at(tx, who)?.is_some_and(|other| other != me.id) {
        return Ok(Err(Why::Taken));
    }
    store::connect_to_provider(tx, me.id, who)?;
    Ok(Ok(()))
}

/// A passkey on a different host cannot replace the provider here.
fn can_disconnect(tx: &Transaction, me: &SignedIn, here: Option<&str>) -> store::Result<bool> {
    if store::connected_to(tx, me.id)?.is_none() {
        return Ok(false);
    }
    if !store::passkeys(tx, me, here)?.iter().any(|one| one.works_here) {
        return Err(ApiError::new(ErrorCode::Conflict, "Make a passkey first.").into());
    }
    Ok(true)
}

pub fn ask_disconnect(
    tx: &Transaction,
    me: &SignedIn,
    here: Option<&str>,
    name: &str,
    input: OnlyQuestion,
) -> store::Result<Asked> {
    if can_disconnect(tx, me, here)? {
        Asked::new(input, Some(vec![format!("{name}. {ENDS}")]))
    } else {
        Asked::already(input, Done {})
    }
}

/// A true result requires invalidating connection attempts under the same writer.
pub fn disconnect(
    tx: &Transaction,
    out: &mut Out,
    me: &SignedIn,
    here: Option<&str>,
    now: Time,
) -> store::Result<bool> {
    still_there(tx, me, now)?;
    if !can_disconnect(tx, me, here)? {
        return Ok(false);
    }
    store::disconnect_from_provider(tx, me.id)?;
    only_here(tx, out, me)?;
    Ok(true)
}

/// Never by a number: in a workspace the same person has another one.
pub fn with_handle(tx: &Transaction, typed: &str) -> store::Result<i64> {
    let found = text::handle(typed).ok().map(|handle| store::account_with(tx, &handle)).transpose()?.flatten();
    let typed = typed.trim().trim_start_matches('@');
    let nobody = || {
        let text = format!("There is nobody called @{typed} on this server.");
        ApiError::new(ErrorCode::NotFound, text).at("account").into()
    };
    found.ok_or_else(nobody)
}

/// Resolve self first. The existence of any other handle is not for everybody.
pub fn whose_link(tx: &Transaction, me: &SignedIn, typed: Option<&str>, now: Time) -> store::Result<Account> {
    still_there(tx, me, now)?;
    let by = store::account(tx, me.id)?;
    let Some(typed) = typed.filter(|typed| text::handle(typed).ok().as_ref() != Some(&by.handle)) else {
        return Ok(by);
    };
    if !by.server_admin {
        return Err(directory::admins_only().into());
    }
    store::account(tx, with_handle(tx, typed)?)
}

pub fn make_link(
    me: SignedIn,
    typed: Option<String>,
    site: &Site,
    actor: store::Actor,
    for_program: bool,
    now: Time,
) -> Result<impl FnOnce(&Transaction, &mut Out) -> store::Result<SignInLink> + use<>, ApiError> {
    let token = secrets::secret()?;
    let url = format!("{}/link#{token}", site.address());
    let hash = secrets::hash(&token);
    Ok(move |tx: &Transaction, out: &mut Out| {
        let of = whose_link(tx, &me, typed.as_deref(), now)?;
        out.note(actor.on("account", of.id).of(of.id));
        let expires_at = store::add_sign_in_link(tx, of.id, Some(me.id), for_program, &hash, now)?;
        Ok(SignInLink { url, expires_at, handle: of.handle })
    })
}

/// What somebody can show again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Passkey,
    /// They have no passkey for an address that counts. The requested address plays no part.
    Provider,
    /// They are connected with a provider that this server has no more.
    OldProvider,
    Nothing,
}

pub fn shows(tx: &Transaction, id: i64, sites: &[Site], issuer: Option<&str>) -> store::Result<Shows> {
    if has_passkey(tx, id, sites)? {
        return Ok(Shows::Passkey);
    }
    Ok(match store::connected_to(tx, id)? {
        None => Shows::Nothing,
        connected if connected.as_deref() == issuer => Shows::Provider,
        Some(_) => Shows::OldProvider,
    })
}

pub fn prove(session: &OpenSession, shows: Shows, provider: Option<&str>) -> Result<(), ApiError> {
    match (shows, provider) {
        (Shows::Provider, Some(name)) => Err(provider_first(name)),
        (Shows::OldProvider, _) if session.passkey.is_none() => {
            let text = "Ask a server admin for a sign-in link to do this.";
            Err(ApiError::new(ErrorCode::Forbidden, text))
        }
        // They came in with a link.
        (Shows::Nothing, _) if session.passkey.is_none() => Ok(()),
        _ => Err(passkey_first()),
    }
}

pub fn passkey_first() -> ApiError {
    let e = ApiError::new(ErrorCode::NeedsPerson, "Use your passkey again to do this.");
    ApiError { prove: Some(Prove::Passkey), ..e }
}

pub fn provider_first(name: &str) -> ApiError {
    let e = ApiError::new(ErrorCode::NeedsPerson, format!("Sign in with {name} again to do this."));
    ApiError { prove: Some(Prove::Provider), ..e }
}

pub fn list(tx: &Transaction, me: &SignedIn, here: Option<&str>) -> store::Result<List<Passkey>> {
    let items = store::passkeys(tx, me, here)?;
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub fn room(tx: &Transaction, me: &SignedIn) -> store::Result<()> {
    if store::passkeys(tx, me, None)?.len() >= MOST as usize {
        let text = format!("You have {MOST} passkeys already. Remove one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

fn own(tx: &Transaction, me: &SignedIn, here: Option<&str>, id: i64) -> store::Result<Passkey> {
    let all = store::passkeys(tx, me, here)?;
    let none = || ApiError::new(ErrorCode::NotFound, "You have no such passkey.");
    Ok(all.into_iter().find(|one| one.id == id).ok_or_else(none)?)
}

pub fn add(
    tx: &Transaction,
    out: &mut Out,
    me: &SignedIn,
    new: &New,
    opening: &Opening,
    now: Time,
) -> store::Result<Passkey> {
    still_there(tx, me, now)?;
    room(tx, me)?;
    let id = store::add_passkey(tx, me.id, new, now)?;
    opening.open(tx, out, me.id, Some(id))?;
    let with = With::Session(OpenSession { passkey: Some(id), ..*me.session()? });
    own(tx, &SignedIn { with, ..me.clone() }, Some(&new.host), id)
}

pub fn rename(
    tx: &Transaction,
    me: &SignedIn,
    here: Option<&str>,
    id: i64,
    name: &str,
    now: Time,
) -> store::Result<Passkey> {
    still_there(tx, me, now)?;
    own(tx, me, here, id)?;
    store::rename_passkey(tx, id, name)?;
    own(tx, me, here, id)
}

/// The passkey with this id, when another one that works here is left without it.
pub fn removable(tx: &Transaction, me: &SignedIn, here: Option<&str>, id: i64) -> store::Result<Passkey> {
    let passkey = own(tx, me, here, id)?;
    if !store::passkeys(tx, me, here)?.iter().any(|one| one.id != id && one.works_here) {
        let text = "This is your last passkey here. Add another one first.";
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(passkey)
}

pub fn remove(
    tx: &Transaction,
    out: &mut Out,
    me: &SignedIn,
    here: Option<&str>,
    id: i64,
    now: Time,
) -> store::Result<Done> {
    still_there(tx, me, now)?;
    removable(tx, me, here, id)?;
    store::remove_passkey(tx, id)?;
    only_here(tx, out, me)?;
    Ok(Done {})
}

/// What [`only_here`] does, for whoever has to say yes to it.
pub const ENDS: &str = "It signs you out everywhere but here, and your access tokens of the server end.";

/// For whoever takes away one of their ways in. A stolen passkey could have made sessions, links and tokens.
pub fn only_here(tx: &Transaction, out: &mut Out, me: &SignedIn) -> store::Result<()> {
    store::end_other_sessions(tx, me.id, me.session()?.id)?;
    store::remove_sign_in_links_of(tx, me.id)?;
    store::remove_account_tokens(tx, me.id)?;
    out.check.push(me.id);
    Ok(())
}

pub fn ask_link(tx: &Transaction, me: &SignedIn, input: MakeSignInLink, now: Time) -> store::Result<Asked> {
    let of = whose_link(tx, me, input.account.as_deref(), now)?;
    let line = format!("@{0}. Whoever opens the link is @{0}.", of.handle);
    let input = MakeSignInLink { account: Some(of.handle), ..input };
    Ok(Asked::new(input, Some(vec![line.clone()]))?.fixed(vec![line, of.id.to_string()]))
}

pub fn ask_revoke(tx: &Transaction, me: &SignedIn, input: RevokeSession, now: Time) -> store::Result<Asked> {
    let session = crate::session::own(tx, me, input.session_id, now)?;
    let device = text::device(&session.user_agent);
    let line = format!("{device}, last used {}", crate::time::ago(session.last_used_at, now));
    let own = session.current.then(|| "This is the one that you are using.".to_string());
    let lines = [line].into_iter().chain(own.clone()).collect();
    // When it was last used moves by itself.
    Ok(Asked::new(input, Some(lines))?.fixed([device].into_iter().chain(own).collect()))
}

pub fn ask_create(tx: &Transaction, me: &SignedIn, input: CreatePasskey) -> store::Result<Asked> {
    let name = input.name.as_deref().map(text::name).transpose().map_err(|e| e.at("name"))?;
    let lines = name.iter().map(|name| text::quoted(name)).collect();
    room(tx, me)?;
    Asked::new(CreatePasskey { name, ..input }, Some(lines))
}

pub fn ask_delete(tx: &Transaction, me: &SignedIn, here: Option<&str>, input: DeletePasskey) -> store::Result<Asked> {
    let passkey = removable(tx, me, here, input.passkey_id)?;
    let line = format!("{}. {ENDS}", text::quoted(&passkey.name));
    Asked::new(input, Some(vec![line]))
}

/// A name the requester supplied wins over the suggestion from the browser.
pub fn passkey_name(question: Option<&crate::questions::Question>, suggested: &str) -> Result<String, ApiError> {
    let asked = question.and_then(|one| one.input["name"].as_str());
    text::name(asked.unwrap_or(suggested)).map_err(|e| e.at("name"))
}
