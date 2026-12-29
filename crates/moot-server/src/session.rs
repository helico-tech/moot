//! A session starts in the same transaction that checks the credential or consumes the link.
use moot_api::{Account, ApiError, Time};

use crate::identity::{Asks, ProviderIdentity as Identity};
use crate::passkeys::{New, Site};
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
