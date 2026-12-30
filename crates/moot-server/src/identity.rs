//! The identity and rights behind a cookie or token, independent of the host.
use crate::store::{self, Transaction, Uid};
use moot_api::{ApiError, ErrorCode, May, Role, Time};
use std::net::IpAddr;

/// A whole IPv6 /64 counts as one address for limits. Mapped IPv4 is still IPv4.
pub fn address_group(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((v6.to_bits() >> 64 << 64).into()),
        v4 => v4,
    }
}

/// Who somebody is at a provider. Nothing else that it says counts.
#[derive(Clone)]
pub struct ProviderIdentity {
    pub issuer: String,
    pub subject: String,
}

/// How often `last_used_at` moves at most.
pub const HOUR: i64 = 3_600_000;
/// How long somebody who showed a passkey or a link can hand out their account.
pub const FRESH: i64 = 10 * 60_000;
/// How a token of the server begins. One of a workspace begins with `moot_`.
pub const SERVER_TOKEN: &str = "moot_server_";

/// Somebody with an account, at the server or in a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    /// Of the account.
    pub id: i64,
    pub uid: Uid,
    pub server_admin: bool,
    pub with: With,
    /// When the key was last used, to the hour. `None`: never.
    pub used_at: Option<Time>,
    /// Of the secret that they came with: see [`crate::secrets::hash`].
    pub hash: [u8; 32],
}

/// What somebody with an account came with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum With {
    /// A browser.
    Session(OpenSession),
    /// A program, with a token of the server: contract.md, section 1, "A token of the server".
    Token(AccountKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenSession {
    pub id: i64,
    /// When a passkey or a link was last shown in it.
    pub verified_at: Time,
    /// The passkey that it was last opened with. `None`: it was a link.
    pub passkey: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountKey {
    pub id: i64,
    pub may: May,
    /// Where one makes another one. `None`: nobody knows at which address people open moot.
    pub page: Option<Box<str>>,
}

impl SignedIn {
    /// The session of their browser. A token has none, and what asks for it is nothing for a program.
    pub fn session(&self) -> Result<&OpenSession, ApiError> {
        match &self.with {
            With::Session(session) => Ok(session),
            With::Token(_) => Err(browsers_only()),
        }
    }

    pub fn session_id(&self) -> Option<i64> {
        self.session().ok().map(|session| session.id)
    }

    pub fn token(&self) -> Option<&AccountKey> {
        match &self.with {
            With::Session(_) => None,
            With::Token(key) => Some(key),
        }
    }
}

impl AccountKey {
    pub fn may_not(&self) -> ApiError {
        token_may_not(self.page.as_deref(), "at /account/tokens")
    }
}

fn token_may_not(page: Option<&str>, place: &str) -> ApiError {
    let at = page.map_or_else(|| format!(" in the web app, {place}."), |page| format!(": {page}"));
    let e = ApiError::new(ErrorCode::Forbidden, format!("This token may not do that. Make one that can{at}"));
    ApiError { open_url: page.map(Into::into), ..e }
}

pub fn browsers_only() -> ApiError {
    ApiError::new(ErrorCode::Forbidden, "Only a browser can do this.")
}

/// Somebody in a workspace: a person or a bot.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Of the user.
    pub id: i64,
    /// In which their id, and that of a token, counts.
    pub workspace: i64,
    /// What they can do with this key: that of the person, or of a member when the key may not manage.
    pub role: Role,
    /// Of the person, whatever they came with.
    pub person: Role,
    pub is_bot: bool,
    pub key: Key,
    /// What the key may do. A session may do everything that its person may.
    pub may: May,
    /// Where one makes a token that may do more. `None`: with a session, or when nobody knows at which address people open moot.
    pub page: Option<Box<str>>,
    /// When the key was last used, to the hour. `None`: never.
    pub used_at: Option<Time>,
}

impl Caller {
    /// A person.
    pub fn new(id: i64, workspace: i64, person: Role, key: Key, may: May, used_at: Option<Time>) -> Self {
        let role = if may == May::Manage { person } else { Role::Member };
        Self { id, workspace, role, person, is_bot: false, key, may, page: None, used_at }
    }

    /// Which token they came with.
    pub fn token(&self) -> Option<i64> {
        match self.key {
            Key::Token(id) => Some(id),
            Key::Session(_) => None,
        }
    }

    /// What only an admin can do: `text` for who is none. An admin whose token stands in the way hears that, because the text would not be
    /// true: contract.md, section 1, "What a token may do".
    pub fn refusal(&self, text: impl Into<String>) -> ApiError {
        if self.person != Role::Member && self.role == Role::Member {
            return self.token_may_not();
        }
        ApiError::new(ErrorCode::Forbidden, text)
    }

    pub fn token_may_not(&self) -> ApiError {
        if self.is_bot {
            let text = "This token may not do that. An admin makes another one under Settings, Bots.";
            return ApiError::new(ErrorCode::Forbidden, text);
        }
        token_may_not(self.page.as_deref(), "under Settings, Access tokens")
    }
}

/// What somebody is signed in with, by its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// In the server's database.
    Session(i64),
    /// In that of the workspace.
    Token(i64),
}

/// Who asks.
#[derive(Debug, Clone, Default)]
pub struct Asks {
    /// `None`: nobody is signed in, or they came with a token of a workspace.
    pub account: Option<SignedIn>,
    /// Who they are in the workspace that they ask. `None`: they are not in it, or it was the server that they asked.
    pub caller: Option<Caller>,
}

pub const ACCOUNT_TOKENS: &str = "/account/tokens";

/// The same recovery link for unknown workspaces and unknown keys. Never consult the directory.
pub fn way_in(e: ApiError, address: Option<String>, workspace: Option<&str>) -> ApiError {
    if e.code != ErrorCode::Unauthorized || e.open_url.is_some() {
        return e;
    }
    let page = match workspace {
        None => ACCOUNT_TOKENS.into(),
        Some(workspace) => format!("/{workspace}/settings/tokens"),
    };
    ApiError { open_url: address.map(|address| (address + &page).into()), ..e }
}

pub fn sign_in_first() -> ApiError {
    ApiError::new(ErrorCode::Unauthorized, "Sign in to go on.")
}

/// For a path that has nothing.
pub fn nothing_here() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "There is nothing here.")
}

/// The same for a workspace that one is not in and for an address that nobody has, so that nobody finds out which there are.
pub fn no_workspace() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "There is no workspace here, or you are not in it.")
}

/// Recheck the key in the transaction that depends on it. A token must still have its promised rights.
pub fn still_there(tx: &Transaction, me: &SignedIn, now: Time) -> store::Result<()> {
    let is_there = match &me.with {
        With::Session(session) => store::still_signed_in(tx, session.id, now)?,
        // By its hash: a later one can have its id.
        With::Token(key) => {
            match store::account_of_token(tx, None, &me.hash, now)?.as_ref().and_then(SignedIn::token) {
                Some(now_is) if now_is.may < key.may => return Err(key.may_not().into()),
                now_is => now_is.is_some(),
            }
        }
    };
    if is_there { Ok(()) } else { Err(sign_in_first().into()) }
}

impl Asks {
    pub fn actor(
        &self,
        op: &'static str,
        noting: moot_api::Noting,
        asked_by: Option<i64>,
    ) -> Result<store::Actor, ApiError> {
        let (by, token, server) = match &self.caller {
            Some(user) => (user.id, user.token(), false),
            None => {
                let account = self.account()?;
                (account.id, account.token().map(|key| key.id), true)
            }
        };
        Ok(store::Actor { op, noting, by, token, asked_by, server })
    }

    /// Who somebody is on the server.
    pub fn account(&self) -> Result<&SignedIn, ApiError> {
        self.account.as_ref().ok_or_else(|| if self.caller.is_some() { browsers_only() } else { sign_in_first() })
    }

    /// Who they are in the workspace that they ask.
    pub fn caller(&self) -> Result<&Caller, ApiError> {
        let Self { account, caller } = self;
        caller.as_ref().ok_or_else(|| if account.is_some() { no_workspace() } else { sign_in_first() })
    }
}
