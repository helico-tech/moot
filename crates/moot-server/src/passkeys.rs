//! Passkeys: where they work, and what goes on between the start and the finish of one. The rules are in contract.md, section 6;
//! the library is in docs/references/passkeys.md.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
#[cfg(not(target_arch = "wasm32"))]
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError, Weak};

#[cfg(not(target_arch = "wasm32"))]
use axum::http::HeaderMap;
use moot_api::{ApiError, ErrorCode, Time};
use openidconnect::{Nonce, PkceCodeVerifier};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use webauthn_rs::prelude::{
    AuthenticationResult, DiscoverableAuthentication, Passkey, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Url, Uuid, Webauthn, WebauthnBuilder, WebauthnError, WebauthnResult,
};
use webauthn_rs_proto::ResidentKeyRequirement;

#[cfg(not(target_arch = "wasm32"))]
use crate::{
    Server,
    log::{Own, event},
    ops::Cx,
};
use crate::{
    input::invalid,
    oidc::{Aim, Browser},
    questions::Seen,
    secrets as auth,
    store::{self, Uid},
};

/// How long the browser has between the start and the finish.
const ATTEMPT: i64 = 5 * 60_000;
/// How many can be under way at the same time.
const ATTEMPTS: usize = 10_000;
/// How many of these one account can have, or one address when nobody is signed in. An office has one address for all.
const SHARE: usize = 20;
/// How many the addresses of one IPv6 /48 have together: that is what one line can get, and it has 65 536 of them.
const NETWORK: usize = 200;
/// The most bytes of what a browser answers.
const MAX_CREDENTIAL: usize = 16 * 1024;
/// The longest id of a passkey that the standard allows.
const MAX_ID: usize = 1023;

/// An address at which passkeys work. There are never more than two, and nothing in a request makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site(Url);

impl Site {
    /// The name that a passkey belongs to.
    pub fn host(&self) -> &str {
        self.0.host_str().unwrap_or_default()
    }

    /// Without a slash at the end.
    pub fn address(&self) -> String {
        self.0.origin().ascii_serialization()
    }
}

/// The addresses that count: first that of `MOOT_URL`, when a browser allows passkeys there, and then `localhost`.
pub fn sites(url: Option<&str>, port: Option<u16>) -> Vec<Site> {
    let local = port.and_then(|port| Url::parse(&format!("http://localhost:{port}")).ok());
    named(url).into_iter().chain(local.map(Site)).collect()
}

/// That of `MOOT_URL`, when a browser allows passkeys there.
fn named(url: Option<&str>) -> Option<Site> {
    let url = url.and_then(|url| Url::parse(url).ok()).filter(|url| match (url.scheme(), url.domain()) {
        ("https", Some(_)) => true,
        (scheme, name) => scheme == "http" && name == Some("localhost"),
    });
    url.map(Site)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn needs_https(url: Option<&str>, external: bool) -> bool {
    match named(url) {
        Some(site) => external && site.0.scheme() != "https",
        None => external || url.is_some(),
    }
}

/// Where the ways to put HTTPS in front of moot are.
#[cfg(not(target_arch = "wasm32"))]
const HTTPS: &str = "https://github.com/helico-tech/moot/blob/main/docs/design/release.md#https-in-front";

#[cfg(not(target_arch = "wasm32"))]
impl Server {
    /// What whoever starts moot has to know before others come, a line each: nobody can sign in where they will open it, or
    /// not with the passkey they have. `at`: where it listens.
    pub async fn warnings(&self, at: SocketAddr) -> store::Result<Vec<Own>> {
        let external = !at.ip().is_loopback();
        let _ = self.health.external.set(external);
        let mut lines = Vec::new();
        if needs_https(self.url.as_deref(), external) {
            let what = "Others need HTTPS and a name to sign in: passkeys do not work without. Put Caddy, Tailscale or a tunnel in \
                        front and set MOOT_URL: {}";
            lines.push(Own::says(what, &[HTTPS.into()]));
        }
        // In the demo nobody needs a passkey, and no command can make a link for it.
        if let Some(site) = named(self.url.as_deref()).filter(|_| !self.demo) {
            let hosts = self.accounts.read(store::passkey_hosts).await?;
            if !hosts.is_empty() && !hosts.iter().any(|host| host == site.host()) {
                let what = "The passkeys on this server are for {} and do not work at {}. Run moot sign-in-link --url {} <your \
                            handle>, open the link and make a new passkey. Then make a link for everybody else in the server \
                            settings, under People.";
                let hosts: Vec<_> = hosts.iter().map(|host| Own::site(host)).collect();
                lines.push(Own::says(what, &[Own::list(&hosts), Own::site(site.host()), Own::site(&site.address())]));
            }
        }
        Ok(lines)
    }
}

/// Which of them a request was sent to.
#[cfg(not(target_arch = "wasm32"))]
pub fn site_of<'a>(sites: &'a [Site], headers: &HeaderMap) -> Option<&'a Site> {
    let host = headers.get("host")?.to_str().ok()?;
    let is_it = |site: &&Site| site.0.authority().eq_ignore_ascii_case(host);
    sites.iter().find(is_it)
}

/// What was checked at the start, for the finish of the same operation.
pub enum What {
    Setup {
        workspace_name: String,
        address: String,
        token: [u8; 32],
        person: Person,
    },
    SignIn(DiscoverableAuthentication),
    /// For the yes to one question, in this session, as the page showed it: see `ops/allow.rs`.
    Allow {
        question: [u8; 32],
        session: i64,
        seen: Seen,
        state: DiscoverableAuthentication,
    },
    Invite {
        workspace: i64,
        token: [u8; 32],
        person: Person,
    },
    /// The way to the login provider can begin.
    ToProvider {
        aim: Aim,
        browser: Browser,
    },
    /// The browser is there.
    AtProvider {
        aim: Aim,
        browser: Browser,
        nonce: Nonce,
        verifier: PkceCodeVerifier,
    },
    /// One more, for the account of this session.
    Another {
        session: i64,
        made: PasskeyRegistration,
    },
}

/// Somebody who is making an account.
pub struct Person {
    pub uid: Uid,
    pub handle: String,
    pub name: String,
    pub made: PasskeyRegistration,
}

/// Whose attempt it is. Somebody who makes too many loses only their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Whose {
    Account(i64),
    /// The client address determined by the trusted host.
    Address(IpAddr),
}

impl Whose {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn of(cx: &Cx) -> Self {
        cx.asks.account.as_ref().map_or(Self::Address(cx.address.ip), |account| Self::Account(account.id))
    }

    /// The same, with all of one IPv6 /48 as one.
    fn line(self) -> Self {
        match self {
            Self::Address(IpAddr::V6(ip)) => Self::Address(IpAddr::V6((ip.to_bits() >> 80 << 80).into())),
            _ => self,
        }
    }
}

struct Attempt {
    key: String,
    whose: Whose,
    since: Time,
    site: Site,
    what: What,
}

/// What `start` keeps for `finish`. After a restart all are gone.
#[derive(Default)]
pub struct Attempts {
    pending: Mutex<VecDeque<Attempt>>,
    connections: Mutex<HashMap<i64, Arc<()>>>,
}

/// Only the account's entry owns this generation. A callback can outlive its one-use attempt,
/// but holding the callback cannot keep a generation alive across disconnect.
#[derive(Clone)]
pub struct ConnectionGeneration(Weak<()>);

impl ConnectionGeneration {
    pub(crate) fn current(&self) -> bool {
        self.0.strong_count() != 0
    }
}

impl Attempts {
    /// The newest attempt ends last. Discard invalidated connections as they reach the back.
    #[cfg(target_arch = "wasm32")]
    pub fn memory_until(&self) -> i64 {
        let mut all = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        while let Some(last) = all.back() {
            match &last.what {
                What::ToProvider { aim, .. } | What::AtProvider { aim, .. } if !aim.current() => {
                    all.pop_back();
                }
                _ => return last.since.0 + ATTEMPT,
            }
        }
        0
    }

    /// A passkey registration belongs to a session, not to a question until finish.
    #[cfg(target_arch = "wasm32")]
    pub fn retire(&self, links: &std::collections::HashSet<[u8; 32]>, ended: impl Fn(Whose, i64) -> bool) {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).retain(|one| {
            let (session, link) = match &one.what {
                What::Allow { question, session, .. } => (Some(*session), Some(question)),
                What::Another { session, .. } => (Some(*session), None),
                What::ToProvider { aim, browser } | What::AtProvider { aim, browser, .. } => {
                    let link = match aim {
                        Aim::Connect { question, .. } => question.as_ref().map(|one| &one.link),
                        Aim::Again { question, .. } => question.as_ref(),
                        _ => None,
                    };
                    (browser.session_id, link)
                }
                _ => return true,
            };
            !session.is_some_and(|id| ended(one.whose, id)) && !link.is_some_and(|link| links.contains(link))
        });
    }

    pub fn connecting(&self, account: i64, now: Time) -> Result<ConnectionGeneration, ApiError> {
        let mut active = self.connections.lock().unwrap_or_else(PoisonError::into_inner);
        if active.len() >= ATTEMPTS && !active.contains_key(&account) {
            // Bound even exchanges that have already left the queue. Never evict another live account.
            self.pending.lock().unwrap_or_else(PoisonError::into_inner).retain(|one| !is_over(one, now));
            active.retain(|_, generation| Arc::weak_count(generation) != 0);
            if active.len() >= ATTEMPTS {
                return Err(too_late());
            }
        }
        Ok(ConnectionGeneration(Arc::downgrade(active.entry(account).or_default())))
    }

    pub fn disconnected(&self, account: i64) {
        self.connections.lock().unwrap_or_else(PoisonError::into_inner).remove(&account);
    }

    pub fn add(&self, whose: Whose, site: &Site, what: What, now: Time) -> Result<String, ApiError> {
        let key = auth::secret()?;
        let mut all = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        // The oldest is in front.
        while all.front().is_some_and(|old| is_over(old, now)) {
            all.pop_front();
        }
        make_room(&mut all, SHARE, |one| one == whose);
        make_room(&mut all, NETWORK, |one| one.line() == whose.line());
        // All places are taken: who came with a few hundred addresses pays for it, and not who has one attempt.
        if all.len() >= ATTEMPTS
            && let Some(most) = who_has_most(&all)
        {
            make_room(&mut all, 1, |one| one.line() == most);
        }
        all.push_back(Attempt { key: key.clone(), whose, since: now, site: site.clone(), what });
        Ok(key)
    }

    /// Whatever comes of it, nobody gets it a second time.
    pub fn take(&self, key: &str, site: &Site, now: Time) -> Result<What, ApiError> {
        let mut all = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let place = all.iter().position(|one| one.key == key).ok_or_else(too_late)?;
        let one = all.remove(place).filter(|one| !is_over(one, now)).ok_or_else(too_late)?;
        if one.site == *site {
            return Ok(one.what);
        }
        // With a passkey or through the login provider.
        Err(refused("another_address"))
    }
}

/// When there are `most` of these already, the oldest of them goes.
fn make_room(all: &mut VecDeque<Attempt>, most: usize, theirs: impl Fn(Whose) -> bool) {
    let mut places = all.iter().enumerate().filter(|(_, one)| theirs(one.whose)).map(|(place, _)| place);
    if let Some(oldest) = places.next()
        && places.count() + 1 >= most
    {
        all.remove(oldest);
    }
}

/// Of several with as many, whoever has the oldest.
fn who_has_most(all: &VecDeque<Attempt>) -> Option<Whose> {
    let mut counts = HashMap::new();
    for one in all {
        *counts.entry(one.whose.line()).or_insert(0) += 1;
    }
    all.iter().rev().map(|one| one.whose.line()).max_by_key(|one| counts.get(one).copied())
}

fn is_over(attempt: &Attempt, now: Time) -> bool {
    attempt.since.0 + ATTEMPT <= now.0
}

/// For whatever needs a passkey, at any other address.
pub fn elsewhere(sites: &[Site]) -> ApiError {
    let open = sites.first().map(|site| format!(" Open moot at {}.", site.address())).unwrap_or_default();
    invalid(format!("Passkeys do not work at this address.{open} Whoever runs it sets the address with MOOT_URL."))
}

/// For an attempt that is not there, and for one of another operation.
pub fn too_late() -> ApiError {
    failed("late");
    invalid("That took too long. Try again.")
}

/// `reason`: a word for the log.
fn refused(reason: &'static str) -> ApiError {
    failed(reason);
    did_not_work()
}

#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
thread_local! {
    static REFUSAL: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// The private Worker sink sees only this synchronous passkey check, never another turn.
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
pub fn observed<T>(check: impl FnOnce() -> T) -> (T, Option<&'static str>) {
    let previous = REFUSAL.take();
    let value = check();
    (value, REFUSAL.replace(previous))
}

fn failed(reason: &'static str) {
    #[cfg(not(target_arch = "wasm32"))]
    event::auth::not_signed_in { with: "passkey", reason }.log();
    #[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
    REFUSAL.set(Some(reason));
    #[cfg(all(target_arch = "wasm32", not(feature = "worker-checks")))]
    let _ = reason;
}

/// What the library has against an answer.
fn against(e: &WebauthnError) -> &'static str {
    match e {
        WebauthnError::InvalidRPOrigin | WebauthnError::InvalidRPIDHash => "another_address",
        WebauthnError::MismatchedChallenge => "another_challenge",
        WebauthnError::UserNotVerified | WebauthnError::UserNotPresent => "nobody_confirmed",
        WebauthnError::CredentialPossibleCompromise => "used_before",
        _ => "does_not_fit",
    }
}

fn did_not_work() -> ApiError {
    invalid("That passkey did not work. Try again.")
}

fn library(site: &Site) -> Result<Webauthn, ApiError> {
    Ok(WebauthnBuilder::new(site.host(), &site.0).and_then(|w| w.rp_name("moot").build()).map_err(broken)?)
}

/// Our side is wrong, and not what a browser sent.
fn broken(_: WebauthnError) -> store::Error {
    #[cfg(not(target_arch = "wasm32"))]
    {
        store::Error::Other("webauthn-rs cannot start".into())
    }
    #[cfg(target_arch = "wasm32")]
    {
        store::Error::Value
    }
}

/// What the browser is to be asked, in the JSON form of the standard.
fn options(options: impl serde::Serialize) -> Result<Map<String, Value>, ApiError> {
    let json = serde_json::to_vec(&options).map_err(store::Error::from)?;
    Ok(serde_json::from_slice(&json).map_err(store::Error::from)?)
}

/// Asks for a new passkey. `have`: those that a device must not have yet.
pub fn ask_for_new(
    site: &Site,
    uid: &Uid,
    handle: &str,
    name: &str,
    have: Vec<Vec<u8>>,
) -> Result<(Map<String, Value>, PasskeyRegistration), ApiError> {
    // A browser offers the passkeys of every port of `localhost` in one list, and there can be a moot on each.
    let handle = if site.host() == "localhost" { format!("{handle} ({})", site.0.authority()) } else { handle.into() };
    let (mut ask, state) =
        library(site)?.start_passkey_registration(Uuid::from_bytes(*uid), &handle, name, Some(have)).map_err(broken)?;
    // The library asks for one that signs in only after a handle was typed. The browser is to find ours by itself.
    if let Some(want) = &mut ask.public_key.authenticator_selection {
        want.resident_key = Some(ResidentKeyRequirement::Required);
        want.require_resident_key = true;
    }
    ask.public_key.extensions = None;
    Ok((options(ask)?, state))
}

/// Asks for any passkey that the device has for this site.
pub fn ask_for_one(site: &Site) -> Result<(Map<String, Value>, DiscoverableAuthentication), ApiError> {
    let (mut ask, state) = library(site)?.start_discoverable_authentication().map_err(broken)?;
    // `conditional` is for a field that offers passkeys while one types. moot has a button.
    ask.mediation = None;
    ask.public_key.extensions = None;
    Ok((options(ask)?, state))
}

/// A passkey that a browser has just made, and that nobody has yet.
pub struct New {
    pub passkey: Passkey,
    pub host: String,
    pub name: String,
}

pub fn new_one(
    site: &Site,
    made: &PasskeyRegistration,
    credential: Map<String, Value>,
    name: String,
) -> Result<New, ApiError> {
    let answer: RegisterPublicKeyCredential = read(credential)?;
    let passkey = library(site)?.finish_passkey_registration(&answer, made).map_err(|e| refused(against(&e)))?;
    if passkey.cred_id().len() > MAX_ID {
        return Err(refused("long_id"));
    }
    Ok(New { passkey, host: site.host().into(), name })
}

/// Whose passkey a browser says that it used, and which one: both are only claims.
pub struct Claim {
    answer: PublicKeyCredential,
    pub uid: Uid,
    pub credential_id: Vec<u8>,
}

pub fn claim(site: &Site, credential: Map<String, Value>) -> Result<Claim, ApiError> {
    let answer: PublicKeyCredential = read(credential)?;
    let (uuid, id) = library(site)?.identify_discoverable_authentication(&answer).map_err(|e| refused(against(&e)))?;
    let (uid, credential_id) = (uuid.into_bytes(), id.to_vec());
    Ok(Claim { answer, uid, credential_id })
}

/// Checks a claim against the passkey that moot has. `None`: the signature is wrong.
pub fn prove(
    site: &Site,
    claim: &Claim,
    state: DiscoverableAuthentication,
    passkey: &Passkey,
) -> Result<Option<AuthenticationResult>, ApiError> {
    let done: WebauthnResult<_> = library(site)?.finish_discoverable_authentication_v2(&claim.answer, state, passkey);
    match done {
        Ok(result) => Ok(Some(result)),
        Err(WebauthnError::AuthenticationFailure | WebauthnError::SignatureInvalid) => Ok(None),
        Err(e) => Err(refused(against(&e))),
    }
}

/// The words of serde would have a part of the answer in them.
fn read<T: DeserializeOwned>(credential: Map<String, Value>) -> Result<T, ApiError> {
    serde_json::from_value(Value::Object(credential)).map_err(|_| refused("no_passkey"))
}

/// Before anything else, so that no attempt is lost by it.
pub fn check_size(credential: &Map<String, Value>) -> Result<(), ApiError> {
    if serde_json::to_vec(credential).map_err(store::Error::from)?.len() > MAX_CREDENTIAL {
        return Err(invalid("Send at most 16 KB.").at("credential"));
    }
    Ok(())
}

/// For one that is not known, or not that of the account that it names.
pub fn unknown() -> ApiError {
    failed("unknown");
    let text = "moot does not know this passkey. It may have been removed, or made at another address.";
    ApiError::new(ErrorCode::Unauthorized, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_addresses_count_and_no_other() {
        let of = |url, port| sites(url, port).iter().map(Site::address).collect::<Vec<_>>();
        let local = "http://localhost:8484".to_string();
        for (url, address) in [
            ("https://chat.example.com", "https://chat.example.com"),
            ("https://Chat.Example.com:443", "https://chat.example.com"),
            ("https://chat.example.com:8443", "https://chat.example.com:8443"),
            ("http://localhost:5173", "http://localhost:5173"),
            ("http://localhost", "http://localhost"),
        ] {
            assert_eq!(of(Some(url), Some(8484)), [address.to_string(), local.clone()], "{url}");
        }
        for url in [
            "http://chat.example.com",
            "https://192.168.1.5",
            "https://[::1]:8484",
            "http://127.0.0.1:8484",
            "http://localhost.example.com",
            "ftp://localhost",
            "nonsense",
        ] {
            assert_eq!(of(Some(url), Some(8484)), [local.as_str()], "{url}");
        }
        assert_eq!(of(None, Some(80)), ["http://localhost"]);
        assert!(of(None, None).is_empty());
    }

    #[test]
    fn connection_generations_are_bounded_and_only_disconnect_their_own_account() {
        let attempts = Attempts::default();
        let start = |id| attempts.connecting(id, Time(0));
        let mut active: Vec<_> = (1..=ATTEMPTS as i64).map(|id| start(id).unwrap()).collect();
        let same = start(1).unwrap();
        assert!(start(0).is_err());
        active.pop();
        let other = start(0).unwrap();
        attempts.disconnected(1);
        let new = start(1).unwrap();
        assert!(!active[0].current() && !same.current());
        assert!(other.current() && new.current() && active[1..].iter().all(ConnectionGeneration::current));
        assert_eq!(attempts.connections.lock().unwrap().len(), ATTEMPTS);
    }

    #[test]
    fn whoever_makes_too_many_attempts_loses_their_own() {
        let site = &sites(None, Some(8484))[0];
        let all = Attempts::default();
        let (_, state) = ask_for_one(site).unwrap();
        let add = |whose, now| all.add(whose, site, What::SignIn(state.clone()), Time(now)).unwrap();
        let count = || all.pending.lock().unwrap().len();
        let at = |ip: &str| Whose::Address(ip.parse().unwrap());
        let others = [add(at("203.0.113.9"), 0), add(at("2001:db8:1:7::"), 0), add(Whose::Account(1), 0)];

        // More than there can be of all together: from one address, from one account, and from a whole /48.
        for whose in [at("198.51.100.1"), Whose::Account(2)] {
            let (first, before) = (add(whose, 1), count());
            let mut last = String::new();
            for _ in 0..=ATTEMPTS {
                last = add(whose, 1);
            }
            assert_eq!(count() - before + 1, SHARE);
            assert!(all.take(&first, site, Time(1)).is_err(), "{whose:?} has more than {SHARE}");
            assert!(all.take(&last, site, Time(1)).is_ok());
        }
        let before = count();
        for i in 0..=ATTEMPTS as u128 {
            add(Whose::Address(IpAddr::V6(((0x2001_0db8_0002_0000 | i) << 64).into())), 1);
        }
        assert_eq!(count() - before, NETWORK);
        for (i, other) in others.iter().enumerate() {
            assert!(all.take(other, site, Time(1)).is_ok(), "{i}");
        }

        // From five hundred addresses, and from fifty /48s, as many from each as it can have: all places are taken.
        let v4 = |i: u32| IpAddr::V4((0xc612_0000 + i % 500).into());
        let v6 = |i: u32| {
            IpAddr::V6(((0x2001_0db8_0100_0000 | (u128::from(i % 50) << 16) | u128::from(i / 50)) << 64).into())
        };
        for flood in [&v4 as &dyn Fn(u32) -> IpAddr, &v6] {
            all.pending.lock().unwrap().clear();
            let others = [add(at("203.0.113.9"), 1), add(at("2001:db8:1:7::"), 1), add(Whose::Account(1), 1)];
            for i in 0..ATTEMPTS as u32 + 100 {
                add(Whose::Address(flood(i)), 1);
            }
            assert_eq!(count(), ATTEMPTS);
            for (i, other) in others.iter().enumerate() {
                assert!(all.take(other, site, Time(1)).is_ok(), "{i} in a flood from {}", flood(0));
            }
        }

        // Of ever more people with one each the oldest goes.
        all.pending.lock().unwrap().clear();
        let first = add(Whose::Account(3), 1);
        for i in 0..ATTEMPTS as i64 {
            add(Whose::Account(10 + i), 1);
        }
        assert_eq!(count(), ATTEMPTS);
        assert!(all.take(&first, site, Time(1)).is_err());
        // Those that took too long go with the next one.
        add(Whose::Account(1), 1 + ATTEMPT);
        assert_eq!(count(), 1);
    }
}
