//! A session starts in the same transaction that checks the credential or consumes the link.
use moot_api::{Account, ApiError, ErrorCode, FinishPasskey, List, Session, Start, StartInvite, Time};
use serde_json::{Map, Value};
use webauthn_rs::prelude::{AuthenticationResult, DiscoverableAuthentication, Passkey};

use crate::identity::{self, Asks, ProviderIdentity as Identity, SignedIn};
use crate::passkeys::{self, New, Site};
use crate::secrets::{hash, secret};
use crate::store::{self, NewAccount, Out, Transaction, Uid};

/// A session that is about to be opened. Its secret is for the browser, once this is written.
pub struct Opening {
    hash: [u8; 32],
    user_agent: String,
    now: Time,
    /// The session that the browser has already, and whose it is.
    was: Option<(i64, i64)>,
}

impl Opening {
    pub fn prepare(asks: &Asks, user_agent: String, now: Time) -> Result<(String, Self), ApiError> {
        let secret = secret()?;
        let was = asks.account.as_ref().and_then(|me| Some((me.session_id()?, me.id)));
        let opening = Self { hash: hash(&secret), user_agent, now, was };
        Ok((secret, opening))
    }

    /// The session that the browser has stays when it is of the same account: with another secret, so that a copy of the old
    /// cookie is worth nothing. One of somebody else stays as it is.
    pub fn open(&self, tx: &Transaction, out: &mut Out, account_id: i64, passkey: Option<i64>) -> store::Result<()> {
        let Self { hash, user_agent, now, was } = self;
        if let Some((session, _)) = was.filter(|(_, of)| *of == account_id)
            && store::renew_session(tx, session, hash, passkey, *now)?
        {
            // A stream that was opened with a copy of the old cookie goes too.
            out.check.push(account_id);
            return Ok(());
        }
        store::add_session(tx, account_id, hash, passkey, user_agent, *now)?;
        if store::end_old_sessions(tx, account_id)? {
            out.check.push(account_id);
        }
        Ok(())
    }

    /// A sign-in never makes a new account. Resolve the connection in the session transaction.
    pub fn open_connected(
        &self,
        tx: &Transaction,
        out: &mut Out,
        who: &Identity,
        sites: &[Site],
        asked_at: Option<Time>,
    ) -> store::Result<Option<i64>> {
        let Some(id) = store::account_at(tx, who)? else { return Ok(None) };
        self.open_from_provider(tx, out, id, sites, asked_at)?;
        Ok(Some(id))
    }

    /// The same for who comes from the login provider, which says when it last asked who they are. For somebody who has a
    /// passkey that counts it does not matter when: that is what they have to show.
    pub fn open_from_provider(
        &self,
        tx: &Transaction,
        out: &mut Out,
        account_id: i64,
        sites: &[Site],
        asked_at: Option<Time>,
    ) -> store::Result<()> {
        self.open(tx, out, account_id, None)?;
        let at = if has_passkey(tx, account_id, sites)? { None } else { asked_at };
        store::set_verified_at(tx, &self.hash, Time(at.map_or(0, |at| at.0.min(self.now.0))))
    }
}

/// Whether they have a passkey for an address that counts.
pub fn has_passkey(tx: &Transaction, account_id: i64, sites: &[Site]) -> store::Result<bool> {
    for site in sites {
        if !store::credential_ids(tx, account_id, site.host())?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What the first person typed, checked before making a passkey.
pub struct Wanted {
    pub workspace_name: String,
    pub address: String,
    pub name: String,
    pub handle: String,
}

impl Wanted {
    pub fn of(workspace_name: &str, address: &str, name: &str, handle: &str) -> Result<Self, ApiError> {
        use crate::text;
        Ok(Self {
            workspace_name: text::name(workspace_name).map_err(|e| e.at("workspace_name"))?,
            address: text::address(address).map_err(|e| e.at("workspace_address"))?,
            name: text::name(name).map_err(|e| e.at("name"))?,
            handle: text::handle(handle).map_err(|e| e.at("handle"))?,
        })
    }
}

/// The server keeps this person's name and the invite hash, not the invite link.
#[derive(Clone)]
pub struct Invited {
    pub token: [u8; 32],
    pub handle: String,
    pub name: String,
}

impl Invited {
    pub fn of(input: &StartInvite) -> Result<Self, ApiError> {
        let name = crate::text::name(&input.name).map_err(|e| e.at("name"))?;
        let handle = crate::text::handle(&input.handle).map_err(|e| e.at("handle"))?;
        Ok(Self { token: hash(&input.token), handle, name })
    }

    pub fn start(
        self,
        attempts: &passkeys::Attempts,
        whose: passkeys::Whose,
        workspace: i64,
        site: &Site,
        now: Time,
    ) -> Result<Start, ApiError> {
        let Self { token, handle, name } = self;
        let uid = crate::secrets::uid()?;
        let (options, made) = passkeys::ask_for_new(site, &uid, &handle, &name, Vec::new())?;
        let person = passkeys::Person { uid, handle, name, made };
        let what = passkeys::What::Invite { workspace, token, person };
        Ok(Start { attempt: attempts.add(whose, site, what, now)?, options })
    }

    pub fn finish(
        attempts: &passkeys::Attempts,
        workspace: i64,
        site: &Site,
        input: FinishPasskey,
        now: Time,
    ) -> Result<(Self, Uid, Way), ApiError> {
        let called = crate::text::name(&input.name).map_err(|e| e.at("name"))?;
        passkeys::check_size(&input.credential)?;
        let (token, person) = match attempts.take(&input.attempt, site, now)? {
            passkeys::What::Invite { workspace: id, token, person } if workspace == id => (token, person),
            _ => return Err(passkeys::too_late()),
        };
        let passkeys::Person { uid, handle, name, made } = person;
        let new = passkeys::new_one(site, &made, input.credential, called)?;
        Ok((Self { token, handle, name }, uid, Way::Passkey(Box::new(new))))
    }
}

/// Whether no account has this handle, and it is not kept for one.
pub fn free_handle(tx: &Transaction, handle: &str, now: Time) -> store::Result<()> {
    if !store::handle_is_free(tx, handle, None, now)? {
        let text = "That handle is taken. If it is yours, sign in.";
        return Err(ApiError::new(ErrorCode::Conflict, text).at("handle").into());
    }
    Ok(())
}

/// How somebody new signs in from now on.
pub enum Way {
    Passkey(Box<New>),
    Provider(Identity),
}

/// Makes an account with its way in, and opens its first session.
pub fn add_person(
    tx: &Transaction,
    out: &mut Out,
    (uid, handle, name): (Uid, &str, &str),
    server_admin: bool,
    way: &Way,
    session: &Opening,
) -> store::Result<Account> {
    let id = store::add_account(tx, &NewAccount { uid, handle, name, server_admin }, session.now)?;
    let passkey = match way {
        Way::Passkey(new) => Some(store::add_passkey(tx, id, new, session.now)?),
        Way::Provider(who) => {
            store::connect_to_provider(tx, id, who)?;
            None
        }
    };
    session.open(tx, out, id, passkey)?;
    store::account(tx, id)
}

/// An answer from a browser and the passkey it names, if we know it.
pub struct Assertion {
    site: Site,
    claim: passkeys::Claim,
    passkey: Option<Passkey>,
}

fn known(tx: &Transaction, site: &Site, claim: &passkeys::Claim) -> store::Result<Option<store::Known>> {
    Ok(store::known_passkey(tx, &claim.credential_id, site.host())?.filter(|known| known.uid == claim.uid))
}

/// Prepare the read. When confirming an action, only the account that was asked can answer.
pub fn lookup_passkey(
    site: Site,
    credential: Map<String, Value>,
    only: Option<Uid>,
) -> Result<impl FnOnce(&Transaction) -> store::Result<Assertion>, ApiError> {
    let claim = passkeys::claim(&site, credential)?;
    if only.is_some_and(|only| only != claim.uid) {
        return Err(passkeys::unknown());
    }
    Ok(move |tx: &Transaction| {
        let passkey = known(tx, &site, &claim)?.map(|known| known.passkey);
        Ok(Assertion { site, claim, passkey })
    })
}

pub struct VerifiedPasskey {
    site: Site,
    claim: passkeys::Claim,
    shown: AuthenticationResult,
}

impl Assertion {
    /// Check the signature outside either transaction.
    pub fn verify(self, state: DiscoverableAuthentication) -> Result<VerifiedPasskey, ApiError> {
        let Self { site, claim, passkey } = self;
        let passkey = passkey.ok_or_else(passkeys::unknown)?;
        let shown = passkeys::prove(&site, &claim, state, &passkey)?.ok_or_else(passkeys::unknown)?;
        Ok(VerifiedPasskey { site, claim, shown })
    }
}

impl VerifiedPasskey {
    pub fn open(
        self,
        tx: &Transaction,
        out: &mut Out,
        opening: &Opening,
        now: Time,
    ) -> store::Result<Option<SignedIn>> {
        // Checking it took a while: it may have been removed.
        let Some(mut known) = known(tx, &self.site, &self.claim)? else { return Ok(None) };
        known.passkey.update_credential(&self.shown);
        store::use_passkey(tx, &known, now)?;
        opening.open(tx, out, known.account_id, Some(known.id))?;
        store::session(tx, &opening.hash, now)
    }
}

pub fn list(tx: &Transaction, me: &SignedIn, now: Time) -> store::Result<List<Session>> {
    let items = store::sessions(tx, me, now)?;
    Ok(List { count: items.len() as u32, limit: store::SESSIONS, truncated: false, next_cursor: None, items })
}

/// The session with this id, if it is theirs.
pub fn own(tx: &Transaction, me: &SignedIn, id: i64, now: Time) -> store::Result<Session> {
    let none = || ApiError::new(ErrorCode::NotFound, "You are not signed in there.");
    Ok(store::sessions(tx, me, now)?.into_iter().find(|one| one.id == id).ok_or_else(none)?)
}

/// Returns whether the browser should forget its cookie.
pub fn revoke(tx: &Transaction, out: &mut Out, me: &SignedIn, id: i64, now: Time) -> store::Result<bool> {
    identity::still_there(tx, me, now)?;
    let session = own(tx, me, id, now)?;
    end(tx, out, me.id, id)?;
    Ok(session.current)
}

/// A program ends its own key and nothing else: the links are of the browsers.
pub fn logout(tx: &Transaction, out: &mut Out, me: &SignedIn) -> store::Result<bool> {
    if let Some(key) = me.token() {
        store::remove_account_token(tx, key.id)?;
        return Ok(false);
    }
    end(tx, out, me.id, me.session()?.id)?;
    Ok(true)
}

fn end(tx: &Transaction, out: &mut Out, account: i64, session: i64) -> store::Result<()> {
    store::end_session(tx, session)?;
    // Whoever was in it may have made some, for others too when this is a server admin.
    store::remove_sign_in_links_of(tx, account)?;
    out.check.push(account);
    Ok(())
}
