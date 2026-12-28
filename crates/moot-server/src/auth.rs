//! Who is asking: a browser by its session cookie, a program by its bearer token.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;

use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use moot_api::{Account, ApiError, AskedHow, ErrorCode, May, Prove, Role, Time};
use sha2::{Digest, Sha256};

use crate::log::{self, Host, event};
use crate::ops::Cx;
use crate::passkeys::{self, New, Site};
use crate::provider::Identity;
use crate::store::{NewAccount, Out, Transaction, Uid};
use crate::{App, Shared, store};

/// How often `last_used_at` moves at most.
const HOUR: i64 = 3_600_000;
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
    /// Of the secret that they came with: see [`hash`].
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

impl Asks {
    /// Who they are in the workspace that they ask.
    pub fn caller(&self) -> Result<&Caller, ApiError> {
        let Self { account, caller } = self;
        caller.as_ref().ok_or_else(|| if account.is_some() { no_workspace() } else { sign_in_first() })
    }
}

/// What signing in and links need to know of the browser that asks, and what it gets with the answer.
#[derive(Debug, Clone, Default)]
pub struct Browser {
    /// What its session cookie is called there, and the one for its way to the login provider.
    name: String,
    tie_name: String,
    /// The address that it asks, where passkeys work there.
    pub site: Option<Site>,
    /// Where people open moot, for a link that somebody sends: `MOOT_URL`, or else where this browser opened it.
    pub address: Option<String>,
    /// The host and the port that it asks.
    pub host: Option<String>,
    /// The value of its session cookie.
    session: Option<String>,
    /// The value of the cookie for its way to the login provider.
    pub tied: Option<String>,
    /// The first 300 characters.
    pub user_agent: String,
    /// Of the token that came with it, one that works or not: see [`hash`].
    pub bearer: Option<[u8; 32]>,
    /// Over what it came. At `/mcp` that says so.
    pub how: AskedHow,
    /// A person says yes here to what a program asked for, with this token: then the answer goes to that.
    pub for_token: Option<i64>,
    /// With the session cookie.
    sent: OnceLock<HeaderMap>,
    tie: OnceLock<HeaderValue>,
}

impl Browser {
    /// The same one, while its person says yes to what somebody else asked for.
    pub fn saying_yes_for(&self, for_token: Option<i64>) -> Self {
        Self { for_token, ..self.clone() }
    }

    pub fn of(server: &Shared, headers: &HeaderMap) -> Self {
        let user_agent = headers.get(header::USER_AGENT).map(|v| String::from_utf8_lossy(v.as_bytes()));
        let user_agent: String = user_agent.unwrap_or_default().chars().take(300).collect();
        let (bearer, how) = (bearer(headers).map(hash), how(headers));
        let https = is_https(server, headers);
        let (name, tie_name) = (cookie_name(COOKIE, https, headers), cookie_name(TIE, https, headers));
        Self {
            site: passkeys::site_of(server.sites(), headers).cloned(),
            address: address_of(server, headers),
            host: text(headers, "host").map(str::to_string),
            session: cookie(headers, &name).map(str::to_string),
            name,
            tied: cookie(headers, &tie_name).map(str::to_string),
            tie_name,
            user_agent,
            bearer,
            how,
            for_token: None,
            sent: OnceLock::new(),
            tie: OnceLock::new(),
        }
    }

    /// The word for the key that came along, one that works or not. With a token the cookie does not count.
    pub fn key(&self) -> Option<&'static str> {
        let session = self.session.as_ref().map(|_| "session");
        self.bearer.map(|_| "token").or(session)
    }

    /// Sends the cookie of a session with the answer: the browser keeps it for 90 days from now. The first one counts.
    pub fn keep(&self, session: &str) {
        self.send(session, 7_776_000, &[]);
    }

    /// The browser throws its cookie away, and the files that it keeps: they can be of a private channel. One that does not know
    /// that header, or that is not on HTTPS or localhost, keeps them.
    pub fn forget(&self) {
        self.send("", 0, &[(HeaderName::from_static("clear-site-data"), HeaderValue::from_static("\"cache\""))]);
    }

    fn send(&self, value: &str, seconds: u32, more: &[(HeaderName, HeaderValue)]) {
        if let Some(cookie) = set_cookie(&self.name, value, seconds) {
            let all = [(header::SET_COOKIE, cookie)].into_iter().chain(more.iter().cloned());
            let _ = self.sent.set(all.collect());
        }
    }

    /// What another call for the same browser sends goes before what this one does: one that signs it out counts.
    pub fn send_what(&self, other: &Self) {
        if let Some(sent) = other.sent.get() {
            let _ = self.sent.set(sent.clone());
        }
    }

    /// Only the browser that has this comes back from the login provider: within 5 minutes.
    pub fn tie(&self, secret: &str) {
        if let Some(cookie) = set_cookie(&self.tie_name, secret, 300) {
            let _ = self.tie.set(cookie);
        }
    }

    /// What goes with the answer.
    pub fn headers(self) -> HeaderMap {
        let mut all = self.sent.into_inner().unwrap_or_default();
        if let Some(tie) = self.tie.into_inner() {
            all.append(header::SET_COOKIE, tie);
        }
        all
    }
}

fn set_cookie(name: &str, value: &str, seconds: u32) -> Option<HeaderValue> {
    let secure = if name.starts_with("__Host-") { "; Secure" } else { "" };
    HeaderValue::from_str(&format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={seconds}{secure}")).ok()
}

/// 32 random bytes from the OS, in 43 characters: what a cookie, a token or a link holds.
pub fn secret() -> Result<String, ApiError> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// The key of an outgoing webhook, in the form that the libraries of Standard Webhooks take.
pub fn signing_key() -> Result<String, ApiError> {
    Ok(format!("{SIGNING_KEY}{}", STANDARD.encode(random::<32>()?)))
}

/// What stands before the base64 of a [`signing_key`].
pub const SIGNING_KEY: &str = "whsec_";

fn random<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| store::Error::Other("no random bytes".into()))?;
    Ok(bytes)
}

/// Whether a text looks like one of [`secret`].
pub fn is_secret(text: &str) -> bool {
    text.len() == 43 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What the workspaces are to know a new account by.
pub fn uid() -> Result<Uid, ApiError> {
    random()
}

/// All that the database keeps of a secret.
pub fn hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// Who is behind a request to the server or to a workspace. One that comes with a cookie must come from moot's own pages, else
/// it is `forbidden`. One with a bearer token may come from anywhere: its cookie is ignored.
pub async fn identify(
    server: &Shared,
    app: Option<&App>,
    headers: &HeaderMap,
    from: Address,
) -> Result<Asks, ApiError> {
    if bearer(headers).is_none() && session_cookie(server, headers).is_some() && !same_origin(headers) {
        return Err(another_site(server, headers, from));
    }
    who(server, app, headers).await
}

/// The same, wherever it comes from. Only for what changes nothing and hands out nothing that another site could read.
pub async fn who(server: &Shared, app: Option<&App>, headers: &HeaderMap) -> Result<Asks, ApiError> {
    if bearer(headers).is_some() {
        return by_token(server, app, headers).await;
    }
    let account = signed_in(server, headers).await?;
    let caller = match (app, &account) {
        (Some(app), Some(account)) => caller(app, account).await?,
        _ => None,
    };
    Ok(Asks { account, caller })
}

/// Who is behind the bearer token of a request, and never behind its cookie. Each token opens one door: that of its workspace, or the
/// server's.
pub async fn by_token(server: &Shared, app: Option<&App>, headers: &HeaderMap) -> Result<Asks, ApiError> {
    if let Some(app) = app {
        return Ok(Asks { account: None, caller: token_caller(app, headers).await? });
    }
    let Some(token) = bearer(headers) else { return Ok(Asks::default()) };
    let (hash, now) = (hash(token), server.clock.now());
    let page = address_of(server, headers).map(|address| (address + ACCOUNT_TOKENS).into());
    let account = server.accounts.read(move |tx| store::account_of_token(tx, page, &hash, now)).await?;
    Ok(Asks { account, caller: None })
}

/// The page of the access tokens of the server.
const ACCOUNT_TOKENS: &str = "/account/tokens";

/// Whose session cookie a request has, wherever it comes from. By itself only for the way back from the login provider, which is
/// another site: there the attempt says that it is meant.
pub async fn signed_in(server: &Shared, headers: &HeaderMap) -> Result<Option<SignedIn>, ApiError> {
    let Some(value) = session_cookie(server, headers) else { return Ok(None) };
    let (hash, now) = (hash(value), server.clock.now());
    Ok(server.accounts.read(move |tx| store::session(tx, &hash, now)).await?)
}

/// Who somebody with an account is in a workspace. `None`: they are not in it.
pub async fn caller(app: &App, account: &SignedIn) -> Result<Option<Caller>, ApiError> {
    let (uid, key, used_at) = (account.uid, Key::Session(account.session()?.id), account.used_at);
    let user = app.store.read(move |tx| store::user_of_account(tx, &uid)).await?;
    Ok(user.map(|(id, role)| Caller::new(id, app.id, role, key, May::Manage, used_at)))
}

/// The user behind a bearer token, and never behind a cookie.
pub async fn token_caller(app: &App, headers: &HeaderMap) -> Result<Option<Caller>, ApiError> {
    let Some(token) = bearer(headers) else { return Ok(None) };
    let (hash, workspace, now) = (hash(token), app.id, app.clock.now());
    let page = address_of(app, headers).map(|address| format!("{address}/{}/settings/tokens", app.address));
    Ok(app.store.read(move |tx| store::token_caller(tx, workspace, page.as_deref(), &hash, now)).await?)
}

/// Whether whoever opened a stream is still who they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Still {
    Here,
    /// Their session goes on, with a secret that they did not come with: a passkey or a link was shown in it since.
    Renewed,
    SignedOut,
    /// Not active in this workspace any more.
    Out,
}

/// Looks the session or the token up again. `account`: whose session it is, when they did not come with a token.
pub async fn still(app: &App, account: Option<&SignedIn>, who: &Caller) -> Result<Still, ApiError> {
    let (id, key, now) = (who.id, who.key, app.clock.now());
    match key {
        Key::Session(session) => {
            let hash = app.accounts.read(move |tx| store::session_hash(tx, session, now)).await?;
            match (hash, account) {
                (None, _) => return Ok(Still::SignedOut),
                (Some(hash), Some(account)) if hash != account.hash => return Ok(Still::Renewed),
                _ => {}
            }
        }
        Key::Token(token) => {
            // The tokens of who is taken out go too: that is still why.
            let look =
                move |tx: &Transaction| Ok((store::still_has_token(tx, token, now)?, store::is_deactivated(tx, id)?));
            if let (false, false) = app.store.read(look).await? {
                return Ok(Still::SignedOut);
            }
        }
    }
    let out = app.store.read(move |tx| store::is_deactivated(tx, id)).await?;
    Ok(if out { Still::Out } else { Still::Here })
}

/// Notes that the caller's session or token is used, at most once an hour. The browser then gets its cookie again, so it
/// keeps it for as long as the session works. When this fails, the call goes on.
pub async fn touch(server: &Shared, app: Option<&App>, cx: &Cx) {
    let now = server.clock.now();
    let before = Time(now.0 - HOUR);
    match (&cx.asks, app) {
        (Asks { account: Some(me), .. }, _) if me.used_at.is_none_or(|at| at <= before) => {
            let (session, hash) = (me.session_id(), me.hash);
            let used = server.accounts.note(move |tx, _| match session {
                Some(session) => store::use_session(tx, session, now, before),
                None => store::use_account_token(tx, &hash, now, before).map(|()| false),
            });
            match used.await {
                Ok(true) => {
                    if let Some(session) = &cx.browser.session {
                        cx.browser.keep(session);
                    }
                }
                // Another call was first, or it has just ended. Or it is a token, whose program keeps it by itself.
                Ok(false) => {}
                Err(e) => {
                    let what = if session.is_some() { "session" } else { "server_token" };
                    event::db::not_noted { what, workspace: None, cause: (&e).into() }.log();
                }
            }
        }
        (Asks { caller: Some(caller), .. }, Some(app)) => drop(use_token(app, caller, caller.used_at).await),
        _ => {}
    }
}

/// The same for a token, for what is no call: a stream at its start and with each ping, and a download. A session does nothing here: its
/// browser has to get the cookie again with that. `used_at`: when it was last used, as far as anybody knows. Gives whether it had to be noted.
pub async fn use_token(app: &App, caller: &Caller, used_at: Option<Time>) -> bool {
    let now = app.clock.now();
    let before = Time(now.0 - HOUR);
    let Some(id) = caller.token().filter(|_| used_at.is_none_or(|at| at <= before)) else { return false };
    if let Err(e) = app.store.note(move |tx, _| store::use_token(tx, id, now, before)).await {
        event::db::not_noted { what: "token", workspace: Some(app.id), cause: (&e).into() }.log();
    }
    true
}

/// A session that is about to be opened. Its secret is for the browser, once this is written.
pub struct Opening {
    hash: [u8; 32],
    user_agent: String,
    now: Time,
    /// The session that the browser has already, and whose it is.
    was: Option<(i64, i64)>,
}

impl Opening {
    pub fn of(server: &Shared, cx: &Cx) -> Result<(String, Self), ApiError> {
        let (secret, now) = (secret()?, server.clock.now());
        let was = cx.asks.account.as_ref().and_then(|me| Some((me.session_id()?, me.id)));
        let user_agent = cx.browser.user_agent.clone();
        Ok((secret.clone(), Self { hash: hash(&secret), user_agent, now, was }))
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
fn has_passkey(tx: &Transaction, account_id: i64, sites: &[Site]) -> store::Result<bool> {
    for site in sites {
        if !store::credential_ids(tx, account_id, site.host())?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What somebody can show again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Passkey,
    /// They have no passkey for an address that counts. Which address was asked plays no part: anybody can write that.
    Provider,
    /// The same, and they are connected with a provider that this server has no more. So the session can be one that came from there.
    OldProvider,
    Nothing,
}

pub async fn shows(server: &Shared, me: &SignedIn) -> Result<Shows, ApiError> {
    let (id, sites, issuer) = (me.id, server.sites().to_vec(), server.provider.as_ref().map(|one| one.issuer()));
    let shows = server.accounts.read(move |tx| {
        if has_passkey(tx, id, &sites)? {
            return Ok(Shows::Passkey);
        }
        Ok(match store::connected_to(tx, id)? {
            None => Shows::Nothing,
            connected if connected == issuer => Shows::Provider,
            Some(_) => Shows::OldProvider,
        })
    });
    Ok(shows.await?)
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

/// Whether whoever asks for something that gives power or takes away everything showed a passkey or a link just now. Only `ops::call`
/// asks it: contract.md, section 6, "A fresh session".
pub async fn fresh(server: &Shared, cx: &Cx) -> Result<(), ApiError> {
    // It asks for nothing, wherever it is open.
    if server.demo {
        return Ok(());
    }
    let me = cx.account()?;
    let session = me.session()?;
    cx.site(server)?;
    if session.verified_at.0 >= server.clock.now().0 - FRESH {
        return Ok(());
    }
    match (shows(server, me).await?, &server.provider) {
        (Shows::Provider, Some(provider)) => Err(provider_first(provider.name())),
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

/// The same for who has only the login provider with this name.
pub fn provider_first(name: &str) -> ApiError {
    let e = ApiError::new(ErrorCode::NeedsPerson, format!("Sign in with {name} again to do this."));
    ApiError { prove: Some(Prove::Provider), ..e }
}

/// Whether the key that asks is still there, in the transaction that depends on it: it may have been ended since. A token has to be one
/// that still may as much as when it was let in.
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

/// Runs something that has more than one step. A client that goes away does not stop it between two of them.
pub async fn to_the_end<T: Send + 'static>(
    work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    log::spawn(work).await.map_err(store::Error::from)?
}

/// Where a request comes from.
#[derive(Debug, Clone, Copy)]
pub struct Address {
    pub ip: IpAddr,
    /// A proxy is in front, and this is its own address: it does not say who asks, or moot cannot believe it. Then all share one limit.
    pub of_a_proxy: bool,
}

impl Address {
    /// For what moot does by itself.
    pub fn here() -> Self {
        Self { ip: Ipv4Addr::LOCALHOST.into(), of_a_proxy: false }
    }
}

/// Where a request comes from, for the limits: a whole /64 counts as one, because that is what one person gets. It is the
/// address of the connection, or what the proxy in front says it was. Only a connection from this machine is a proxy, and
/// one from a private address when `MOOT_URL` is https: anybody else could write there what they like.
pub fn address(server: &Shared, headers: &HeaderMap, peer: IpAddr) -> Address {
    // `::ffff:10.0.0.1` is what an IPv4 address looks like to a server that listens on `[::]`.
    let peer = peer.to_canonical();
    let private = match peer {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(ip) => ip.is_unique_local(),
    };
    let https = server.url.as_deref().is_some_and(|url| url.starts_with("https://"));
    let proxy = peer.is_loopback() || (private && https);
    // The last one is what our own proxy added; those before it came with the request.
    let last = headers.get_all("x-forwarded-for").into_iter().next_back().filter(|_| proxy);
    let said = last.and_then(|v| v.to_str().ok()?.rsplit(',').next()?.trim().parse::<IpAddr>().ok());
    let ip = match said.map_or(peer, |ip| ip.to_canonical()) {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() >> 64 << 64).into(),
        ip => ip,
    };
    // moot itself speaks no TLS.
    Address { ip, of_a_proxy: said.is_none() && is_https(server, headers) }
}

/// For a request that a page of another site sent, or that looks so because a proxy changes `Host`. It counts for its address.
pub fn another_site(server: &Shared, headers: &HeaderMap, from: Address) -> ApiError {
    let host = |name| text(headers, name).map(|text| Host::of(text.split_once("://").map_or(text, |(_, host)| host)));
    let origin = host("origin");
    event::auth::wrong_site { host: host("host").unwrap_or_else(|| Host::of("")), origin }.log();
    let e = ApiError::new(ErrorCode::Forbidden, "This request came from another site.");
    slow_down(server, "site", from).unwrap_or(e)
}

/// For a key that does not work: a token, a session, a link, the address of a webhook. `e` is what one hears of it, until too many of
/// that kind come from one address. It is asked only here, behind the look-up: else one script with an old token would shut out everybody beside it.
/// docs/design/log.md, section 1, "Wrong keys".
pub fn wrong_key(server: &Shared, kind: &'static str, from: Address, e: ApiError) -> ApiError {
    event::auth::bad_key { kind }.log();
    if let Some(tries) = server.buckets.guessed(from.ip) {
        event::auth::guessing { ip: from.ip, tries: tries.into() }.log();
    }
    slow_down(server, kind, from).unwrap_or(e)
}

fn slow_down(server: &Shared, kind: &'static str, from: Address) -> Option<ApiError> {
    server.limits.then(|| server.buckets.check_wrong(kind, from).err()).flatten()
}

/// For whoever has no key, or one that does not work any more: where a person finds a way in. It is made of what was asked, and of nothing
/// that the server knows. `path`: what was asked, the server or a workspace. In both that is where one makes a token.
pub fn with_way_in(e: ApiError, server: &Shared, headers: &HeaderMap, path: &str) -> ApiError {
    // An operation can know a better one: `invite.join`.
    if e.code != ErrorCode::Unauthorized || e.open_url.is_some() {
        return e;
    }
    let page = match path.split('/').nth(1) {
        Some("api" | "mcp") | None => ACCOUNT_TOKENS.into(),
        Some(workspace) => format!("/{workspace}/settings/tokens"),
    };
    ApiError { open_url: address_of(server, headers).map(|address| (address + &page).into()), ..e }
}

/// Where people open moot: `MOOT_URL`, or else where this request went.
fn address_of(server: &Shared, headers: &HeaderMap) -> Option<String> {
    let scheme = if is_https(server, headers) { "https" } else { "http" };
    server.url.clone().or(text(headers, "host").map(|host| format!("{scheme}://{host}")))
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

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// Over what a request came, but for MCP and webhooks: their address says it.
pub fn how(headers: &HeaderMap) -> AskedHow {
    match bearer(headers) {
        None => AskedHow::Web,
        // So our own command line begins.
        Some(_) if text(headers, "user-agent").is_some_and(|agent| agent.starts_with("moot/")) => AskedHow::Cli,
        Some(_) => AskedHow::Http,
    }
}

/// Whether it came with a bearer token, one that works or not.
pub fn has_token(headers: &HeaderMap) -> bool {
    bearer(headers).is_some()
}

/// Another scheme, such as the `Basic` of a proxy in front, is not for moot.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = text(headers, "authorization")?;
    let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let all = headers.get_all(header::COOKIE).into_iter().filter_map(|v| v.to_str().ok());
    all.flat_map(|v| v.split(';')).filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v)
}

const COOKIE: &str = "moot_session";
const TIE: &str = "moot_oidc";

/// The one name that fits this request. A browser has one set of cookies for all ports of a name, so on plain HTTP the port is in
/// it: else signing in to one moot on `localhost` would sign out of the other.
fn cookie_name(name: &str, https: bool, headers: &HeaderMap) -> String {
    if https {
        // A page on plain HTTP can set `moot_session`, but no name that starts like this.
        return format!("__Host-{name}");
    }
    let port =
        text(headers, "host").and_then(|host| host.rsplit_once(':')).and_then(|(_, port)| port.parse::<u16>().ok());
    port.map_or(name.into(), |port| format!("{name}_{port}"))
}

/// The secret of the session, when the request brings one.
fn session_cookie<'a>(server: &Shared, headers: &'a HeaderMap) -> Option<&'a str> {
    cookie(headers, &cookie_name(COOKIE, is_https(server, headers), headers))
}

fn is_https(server: &Shared, headers: &HeaderMap) -> bool {
    let ours = server.url.as_deref().and_then(|url| url.strip_prefix("https://"));
    text(headers, "x-forwarded-proto") == Some("https")
        || ours.zip(text(headers, "host")).is_some_and(|(ours, host)| ours.eq_ignore_ascii_case(host))
}

/// Whether it says that it comes from here. `None`: it does not say where from. Host and port only: TLS may end at a proxy in front.
fn origin_is_ours(headers: &HeaderMap) -> Option<bool> {
    headers.contains_key("origin").then(|| {
        text(headers, "origin")
            .and_then(|origin| origin.split_once("://"))
            .zip(text(headers, "host"))
            .is_some_and(|((_, from), host)| from.eq_ignore_ascii_case(host))
    })
}

/// Whether a page of another site sent this. A program says nothing about it.
pub fn from_another_site(headers: &HeaderMap) -> bool {
    origin_is_ours(headers) == Some(false)
}

/// A browser says where a request comes from.
fn same_origin(headers: &HeaderMap) -> bool {
    let site = headers.contains_key("sec-fetch-site").then(|| text(headers, "sec-fetch-site") == Some("same-origin"));
    match (origin_is_ours(headers), site) {
        (None, None) => false,
        (origin, site) => origin.unwrap_or(true) && site.unwrap_or(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Kind, Store};
    use crate::{Clock, Settings};

    #[test]
    fn the_address_of_whoever_asks() {
        let clock = Clock::default();
        let accounts = Store::in_memory(Kind::Server, clock.clone()).unwrap();
        let mut server = Shared::new(accounts, Settings { clock, ..Default::default() });
        let none: &[&str] = &[];
        let https = Some("https://chat.example.com");
        for (url, peer, forwarded, from) in [
            (None, "203.0.113.9", none, "203.0.113.9"),
            (None, "203.0.113.9", &["198.51.100.1"], "203.0.113.9"),
            (https, "203.0.113.9", &["198.51.100.1"], "203.0.113.9"),
            // A proxy on this machine.
            (None, "127.0.0.1", none, "127.0.0.1"),
            (None, "127.0.0.1", &["198.51.100.1"], "198.51.100.1"),
            (None, "::1", &["198.51.100.1"], "198.51.100.1"),
            (None, "::ffff:127.0.0.1", &["198.51.100.1"], "198.51.100.1"),
            (None, "127.0.0.1", &["10.9.9.9, 198.51.100.1"], "198.51.100.1"),
            (None, "127.0.0.1", &["10.9.9.9", "10.9.9.8 ,198.51.100.1 "], "198.51.100.1"),
            (None, "127.0.0.1", &["198.51.100.1, nonsense"], "127.0.0.1"),
            (None, "127.0.0.1", &[""], "127.0.0.1"),
            // One beside it, such as Caddy in Docker: only when somebody set up HTTPS.
            (None, "172.18.0.2", &["198.51.100.1"], "172.18.0.2"),
            (Some("http://chat.example.com"), "172.18.0.2", &["198.51.100.1"], "172.18.0.2"),
            (https, "172.18.0.2", &["198.51.100.1"], "198.51.100.1"),
            (https, "::ffff:172.18.0.2", &["198.51.100.1"], "198.51.100.1"),
            (https, "fd00::2", &["198.51.100.1"], "198.51.100.1"),
            (https, "172.18.0.2", none, "172.18.0.2"),
            // One person has as many as they like of these.
            (None, "2001:db8:1:2:3:4:5:6", none, "2001:db8:1:2::"),
            (None, "127.0.0.1", &["2001:db8:1:2:ffff::1"], "2001:db8:1:2::"),
            (None, "::ffff:203.0.113.9", none, "203.0.113.9"),
        ] {
            server.settings.url = url.map(str::to_string);
            let mut headers = HeaderMap::new();
            for line in forwarded {
                headers.append("x-forwarded-for", HeaderValue::from_str(line).unwrap());
            }
            let got = address(&server, &headers, peer.parse().unwrap());
            assert_eq!(got.ip, from.parse::<IpAddr>().unwrap(), "{url:?}, {peer}, {forwarded:?}");
        }
    }
}
