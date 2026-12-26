//! Who is asking: a browser by its session cookie, a program by its bearer token.

use std::net::{IpAddr, Ipv6Addr};
use std::sync::OnceLock;

use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::phc::PasswordHash};
use axum::http::{HeaderMap, HeaderValue, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::{ApiError, ErrorCode, Role, Time};
use sha2::{Digest, Sha256};

use crate::ops::Cx;
use crate::store::Uid;
use crate::{App, Shared, log, store};

/// How many characters a new password must have.
pub const MIN_PASSWORD: u32 = 10;
/// How many passwords are hashed at a time: each takes 19 MiB and a whole core.
pub const HASHERS: usize = 4;
/// A hash that no password fits, with the numbers of the real ones: salt and hash are all zeros.
const NOBODY: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
/// How often `last_used_at` moves at most.
const HOUR: i64 = 3_600_000;

/// Somebody with an account, in a browser with its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    /// Of the account.
    pub id: i64,
    pub uid: Uid,
    pub server_admin: bool,
    /// The id of the session.
    pub session: i64,
    /// When the session was last used, to the hour.
    pub used_at: Time,
}

/// Somebody in a workspace: a person or a bot.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Of the user.
    pub id: i64,
    /// In which their id, and that of a token, counts.
    pub workspace: i64,
    pub role: Role,
    pub key: Key,
    /// When the key was last used, to the hour. `None`: never.
    pub used_at: Option<Time>,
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
    /// `None`: nobody is signed in, or they came with a token.
    pub account: Option<SignedIn>,
    /// Who they are in the workspace that they ask. `None`: they are not in it, or it was the server that they asked.
    pub caller: Option<Caller>,
}

/// What signing in and links need to know of the browser that asks, and the cookie that it gets with the answer.
#[derive(Debug, Default)]
pub struct Browser {
    https: bool,
    /// Where people open moot, for a link that somebody sends: `MOOT_URL`, or else where this browser opened it.
    pub address: Option<String>,
    /// The value of its session cookie.
    session: Option<String>,
    /// The first 300 characters.
    pub user_agent: String,
    cookie: OnceLock<HeaderValue>,
}

impl Browser {
    pub fn of(server: &Shared, headers: &HeaderMap) -> Self {
        let user_agent = headers.get(header::USER_AGENT).map(|v| String::from_utf8_lossy(v.as_bytes()));
        let https = is_https(server, headers);
        let opened = text(headers, "host").map(|host| format!("{}://{host}", if https { "https" } else { "http" }));
        Self {
            https,
            address: server.url.clone().or(opened),
            session: cookie(headers, cookie_name(server, headers)).map(str::to_string),
            user_agent: user_agent.unwrap_or_default().chars().take(300).collect(),
            cookie: OnceLock::new(),
        }
    }

    /// Sends the cookie of a session with the answer: the browser keeps it for 90 days from now. The first one counts.
    pub fn keep(&self, session: &str) {
        self.send(session, 7_776_000);
    }

    /// The browser throws its cookie away.
    pub fn forget(&self) {
        self.send("", 0);
    }

    fn send(&self, value: &str, seconds: u32) {
        let (name, secure) = if self.https { (SECURE_COOKIE, "; Secure") } else { (COOKIE, "") };
        let cookie = format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={seconds}{secure}");
        if let Ok(cookie) = HeaderValue::from_str(&cookie) {
            let _ = self.cookie.set(cookie);
        }
    }

    /// The `Set-Cookie` of the answer.
    pub fn cookie(self) -> Option<HeaderValue> {
        self.cookie.into_inner()
    }
}

/// 32 random bytes from the OS, in 43 characters: what a cookie, a token or a link holds.
pub fn secret() -> Result<String, ApiError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| store::Error::Other(format!("no random bytes: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// What the workspaces are to know a new account by.
pub fn uid() -> Result<Uid, ApiError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| store::Error::Other(format!("no random bytes: {e}")))?;
    Ok(bytes)
}

/// All that the database keeps of a secret.
pub fn hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// Who is behind a request to the server or to a workspace. One that comes with a cookie must come from moot's own pages, else
/// it is `forbidden`. One with a bearer token may come from anywhere: its cookie is ignored, and to the server it is nobody.
pub async fn identify(server: &Shared, app: Option<&App>, headers: &HeaderMap) -> Result<Asks, ApiError> {
    if bearer(headers).is_some() {
        let Some(app) = app else { return Ok(Asks::default()) };
        return Ok(Asks { account: None, caller: token_caller(app, headers).await? });
    }
    let Some(value) = cookie(headers, cookie_name(server, headers)) else { return Ok(Asks::default()) };
    if !same_origin(headers) {
        return Err(ApiError::new(ErrorCode::Forbidden, "This request came from another site."));
    }
    let (hash, now) = (hash(value), server.clock.now());
    let account = server.accounts.read(move |tx| store::session(tx, &hash, now)).await?;
    let caller = match (app, &account) {
        (Some(app), Some(account)) => caller(app, account).await?,
        _ => None,
    };
    Ok(Asks { account, caller })
}

/// Who somebody with an account is in a workspace. `None`: they are not in it.
async fn caller(app: &App, account: &SignedIn) -> Result<Option<Caller>, ApiError> {
    let (uid, key, used_at) = (account.uid, Key::Session(account.session), Some(account.used_at));
    let user = app.store.read(move |tx| store::user_of_account(tx, &uid)).await?;
    Ok(user.map(|(id, role)| Caller { id, workspace: app.id, role, key, used_at }))
}

/// The user behind a bearer token, and never behind a cookie.
pub async fn token_caller(app: &App, headers: &HeaderMap) -> Result<Option<Caller>, ApiError> {
    let Some(token) = bearer(headers) else { return Ok(None) };
    let (hash, workspace) = (hash(token), app.id);
    Ok(app.store.read(move |tx| store::token_caller(tx, workspace, &hash)).await?)
}

/// Whether whoever opened a stream is still who they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Still {
    Here,
    SignedOut,
    /// Not active in this workspace any more.
    Out,
}

/// Looks the session or the token up again, by its id: the secret in a cookie can change.
pub async fn still(app: &App, who: &Caller) -> Result<Still, ApiError> {
    let (id, key, now) = (who.id, who.key, app.clock.now());
    let works = match key {
        Key::Session(session) => app.accounts.read(move |tx| store::still_signed_in(tx, session, now)).await?,
        Key::Token(token) => app.store.read(move |tx| store::still_has_token(tx, token)).await?,
    };
    if !works {
        return Ok(Still::SignedOut);
    }
    let out = app.store.read(move |tx| store::is_deactivated(tx, id)).await?;
    Ok(if out { Still::Out } else { Still::Here })
}

/// Notes that the caller's session or token is used, at most once an hour. The browser then gets its cookie again, so it
/// keeps it for as long as the session works. When this fails, the call goes on.
pub async fn touch(server: &Shared, app: Option<&App>, cx: &Cx) {
    let now = server.clock.now();
    let before = Time(now.0 - HOUR);
    let failed = |e| log(format_args!("Cannot note that a session or token was used: {e}"));
    match (&cx.asks, app) {
        (Asks { account: Some(SignedIn { session, used_at, .. }), .. }, _) if *used_at <= before => {
            let session = *session;
            match server.accounts.write(move |tx, _| store::use_session(tx, session, now, before)).await {
                Ok(true) => {
                    if let Some(session) = &cx.browser.session {
                        cx.browser.keep(session);
                    }
                }
                // Another call was first, or it has just ended.
                Ok(false) => {}
                Err(e) => failed(e),
            }
        }
        (Asks { caller: Some(Caller { key: Key::Token(id), used_at, .. }), .. }, Some(app))
            if used_at.is_none_or(|at| at <= before) =>
        {
            let id = *id;
            if let Err(e) = app.store.write(move |tx, _| store::use_token(tx, id, now, before)).await {
                failed(e);
            }
        }
        _ => {}
    }
}

/// argon2id, 19 MiB, 2 passes, 1 lane: the crate's defaults. Never call it with a transaction open.
pub async fn hash_password(server: &Shared, password: String) -> Result<String, ApiError> {
    let hash = slowly(server, move || {
        Argon2::default().hash_password(password.as_bytes()).map(|hash: PasswordHash| hash.to_string())
    });
    Ok(hash.await?.map_err(|e| store::Error::Other(format!("cannot hash a password: {e}")))?)
}

/// Whether this password fits the hash. Without one the answer is no, and takes as long. Never call it with a transaction
/// open.
pub async fn check_password(server: &Shared, password: String, hash: Option<String>) -> Result<bool, ApiError> {
    slowly(server, move || {
        let hash = hash.as_deref().unwrap_or(NOBODY);
        Argon2::default().verify_password(password.as_bytes(), hash).is_ok()
    })
    .await
}

/// Waits for its turn. It keeps its place until it is done, also when the client has gone.
async fn slowly<T: Send + 'static>(server: &Shared, f: impl FnOnce() -> T + Send + 'static) -> Result<T, ApiError> {
    let turn = server.hashers.clone().acquire_owned().await;
    let done = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        f()
    });
    Ok(done.await.map_err(|e| store::Error::Other(e.to_string()))?)
}

/// Runs something that has more than one step. A client that goes away does not stop it between two of them.
pub async fn to_the_end<T: Send + 'static>(
    work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::spawn(work).await.map_err(|e| store::Error::Other(e.to_string()))?
}

/// Where a request comes from, for the limits: a whole /64 counts as one, because that is what one person gets. It is the
/// address of the connection, or what the proxy in front says it was. Only a connection from this machine is a proxy, and
/// one from a private address when `MOOT_URL` is https: anybody else could write there what they like.
pub fn address(server: &Shared, headers: &HeaderMap, peer: IpAddr) -> IpAddr {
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
    match said.map_or(peer, |ip| ip.to_canonical()) {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() >> 64 << 64).into(),
        ip => ip,
    }
}

pub fn sign_in_first() -> ApiError {
    ApiError::new(ErrorCode::Unauthorized, "Sign in to go on.")
}

/// The same for a workspace that one is not in and for an address that nobody has, so that nobody finds out which there are.
pub fn no_workspace() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "There is no workspace here, or you are not in it.")
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// Another scheme, such as the password of a proxy in front, is not for moot.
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
/// A page on plain HTTP can set `moot_session`, but no name that starts like this.
const SECURE_COOKIE: &str = "__Host-moot_session";

/// The one name that fits this request.
fn cookie_name(server: &Shared, headers: &HeaderMap) -> &'static str {
    if is_https(server, headers) { SECURE_COOKIE } else { COOKIE }
}

fn is_https(server: &Shared, headers: &HeaderMap) -> bool {
    let ours = server.url.as_deref().and_then(|url| url.strip_prefix("https://"));
    text(headers, "x-forwarded-proto") == Some("https")
        || ours.zip(text(headers, "host")).is_some_and(|(ours, host)| ours.eq_ignore_ascii_case(host))
}

/// A browser says where a request comes from. Host and port only: TLS may end at a proxy in front.
fn same_origin(headers: &HeaderMap) -> bool {
    let origin = headers.contains_key("origin").then(|| {
        text(headers, "origin")
            .and_then(|origin| origin.split_once("://"))
            .zip(text(headers, "host"))
            .is_some_and(|((_, from), host)| from.eq_ignore_ascii_case(host))
    });
    let site = headers.contains_key("sec-fetch-site").then(|| text(headers, "sec-fetch-site") == Some("same-origin"));
    match (origin, site) {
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
            assert_eq!(got, from.parse::<IpAddr>().unwrap(), "{url:?}, {peer}, {forwarded:?}");
        }
    }

    /// One that cannot be read would be refused at once, and tell which handles exist.
    #[test]
    fn the_hash_of_nobody_takes_as_long_as_a_real_one() {
        let real: PasswordHash = Argon2::default().hash_password(b"ten or more").unwrap();
        let nobody = PasswordHash::new(NOBODY).unwrap();
        assert_eq!((nobody.algorithm, nobody.version, &nobody.params), (real.algorithm, real.version, &real.params));
        assert_eq!(nobody.hash.unwrap().as_ref().len(), real.hash.unwrap().as_ref().len());
        let no = Argon2::default().verify_password(b"ten or more", NOBODY).unwrap_err();
        assert_eq!(no, argon2::password_hash::Error::PasswordInvalid);
    }
}
