//! OpenID Connect on both hosts. Only the host's HTTP client can connect to a provider.
//! See docs/references/login-provider.md for the rules on destinations, redirects and response limits.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use moot_api::{Account, ApiError, ErrorCode, Time, ToProvider};
use openidconnect::core::{
    CoreAuthPrompt, CoreAuthenticationFlow, CoreClient, CoreClientAuthMethod, CoreProviderMetadata,
};
pub use openidconnect::{AsyncHttpClient, HttpRequest, HttpResponse};
use openidconnect::{
    AuthType, AuthorizationCode, ClaimsVerificationError, ClientId, ClientSecret, CsrfToken, DiscoveryError,
    EndpointMaybeSet, EndpointNotSet, EndpointSet, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl,
    RequestTokenError,
};

use crate::credentials::{self, Shows};
use crate::identity::{FRESH, ProviderIdentity, SignedIn};
use crate::input::invalid;
use crate::passkeys::{Attempts, ConnectionGeneration, Site, What, Whose};
use crate::questions::Question;
use crate::session::{Invited, Way};
use crate::store::Uid;
use crate::{Clock, secrets};

/// How long its addresses and keys are kept.
const KEEP: i64 = 5 * 60_000;
/// The longest path to come back to.
const MAX_PATH: usize = 1000;
/// The longest that the standard allows.
const MAX_SUBJECT: usize = 255;

type Client =
    CoreClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointMaybeSet, EndpointMaybeSet>;

/// What stands on the button, without the space around it.
pub fn name(text: &str) -> Result<String, String> {
    let name = text.trim();
    match name.is_empty() || name.chars().count() > 40 || name.contains(char::is_control) {
        true => Err("use 1 to 40 characters".into()),
        false => Ok(name.into()),
    }
}

/// A path of this server, to come back to. It goes behind the address of the site, so it leads nowhere else.
pub fn path(to: String) -> Result<String, ApiError> {
    let fine = |b: u8| b.is_ascii_graphic() && !b"\\#".contains(&b);
    if to.len() > MAX_PATH || !to.starts_with('/') || to.starts_with("//") || !to.bytes().all(fine) {
        return Err(invalid("Write a path of this server, such as /.").at("to"));
    }
    Ok(to)
}

/// The address of a provider, as somebody wrote it: `https://`, or `http://localhost` for a try.
pub fn issuer(text: &str) -> Result<IssuerUrl, String> {
    let is_good = |url: &IssuerUrl| match url.url().scheme() {
        "https" => true,
        scheme => scheme == "http" && url.url().host_str() == Some("localhost"),
    };
    let wrong = || "write it like https://id.example.com".to_string();
    IssuerUrl::new(text.into()).ok().filter(is_good).ok_or_else(wrong)
}

/// What somebody goes to the provider for. `to`: where they were going.
#[derive(Clone)]
pub enum Aim {
    SignIn {
        to: String,
    },
    /// Somebody new, with an invite. `workspace`: its address.
    Join {
        workspace: Arc<str>,
        id: i64,
        invited: Invited,
    },
    /// The account of this session is theirs from now on.
    Connect {
        generation: ConnectionGeneration,
        session: i64,
        to: String,
        /// Of a program that asked for it.
        question: Option<Box<Question>>,
    },
    /// The same person shows that it is them.
    Again {
        session: i64,
        to: String,
        /// The hash of the link, when it is the proof for one question.
        question: Option<[u8; 32]>,
    },
}

impl Aim {
    pub fn current(&self) -> bool {
        !matches!(self, Self::Connect { generation, .. } if !generation.current())
    }

    /// The page that they came from.
    pub fn page(&self) -> String {
        match self {
            Self::SignIn { .. } => "/login".into(),
            Self::Join { workspace, .. } => format!("/{workspace}/invite"),
            Self::Connect { to, .. } | Self::Again { to, .. } => to.clone(),
        }
    }
}

/// An existing account must choose whether to join. Only a new identity registers and joins in one go.
/// If the invite ended while the browser was away, its own page explains what happened.
pub async fn join(
    workspace: &str,
    connected: bool,
    who: ProviderIdentity,
    register: impl AsyncFnOnce(Uid, Way) -> Result<Account, ApiError>,
) -> Result<String, ApiError> {
    if !connected {
        match register(secrets::uid()?, Way::Provider(who)).await {
            Ok(_) => return Ok(format!("/{workspace}/c/general")),
            Err(e) if matches!(e.code, ErrorCode::Gone | ErrorCode::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(format!("/{workspace}/invite"))
}

pub fn again(shows: Shows, me: &SignedIn, to: String, question: Option<[u8; 32]>) -> Result<Aim, ApiError> {
    match shows {
        Shows::Provider => Ok(Aim::Again { session: me.session()?.id, to, question }),
        Shows::Passkey => Err(credentials::passkey_first()),
        Shows::OldProvider | Shows::Nothing => {
            Err(ApiError::new(ErrorCode::Conflict, "Your account is not connected."))
        }
    }
}

/// A signed token alone is not proof of a recent sign-in by the person who asked.
pub fn check_again(account: Option<i64>, me: i64, asked_at: Option<Time>, now: Time) -> Result<(), Why> {
    if account != Some(me) {
        return Err(Why::Other);
    }
    if asked_at.is_none_or(|at| at.0 < now.0 - FRESH) {
        return Err(Why::Stale);
    }
    Ok(())
}

/// Why it did not work, in a word that the page knows: contract.md has the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Cancelled,
    Late,
    Failed,
    Unreachable,
    Unknown,
    Taken,
    Other,
    Stale,
}

impl Why {
    pub fn back(self, page: &str) -> String {
        // A late callback no longer belongs to the page that started it.
        let page = if self == Self::Late { "/login" } else { page };
        format!("{page}{}provider={}", if page.contains('?') { '&' } else { '?' }, self.word())
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Late => "late",
            Self::Failed => "failed",
            Self::Unreachable => "unreachable",
            Self::Unknown => "unknown",
            Self::Taken => "taken",
            Self::Other => "other",
            Self::Stale => "stale",
        }
    }
}

/// The host can bind the tie cookie to the current account and session as well.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Browser {
    tie: [u8; 32],
    account: Option<(i64, [u8; 32])>,
    pub(crate) session_id: Option<i64>,
}

impl Browser {
    pub fn new(secret: &str, me: Option<&SignedIn>) -> Self {
        Self {
            tie: secrets::hash(secret),
            account: me.map(|me| (me.id, me.hash)),
            session_id: me.and_then(SignedIn::session_id),
        }
    }
}

/// The first step. Only the cookie carries the secret; the URL names a one-use attempt.
pub fn begin(
    attempts: &Attempts,
    whose: Whose,
    site: &Site,
    aim: Aim,
    me: Option<&SignedIn>,
    now: Time,
) -> Result<(ToProvider, String), ApiError> {
    let secret = secrets::secret()?;
    let what = What::ToProvider { aim, browser: Browser::new(&secret, me) };
    let key = attempts.add(whose, site, what, now)?;
    Ok((ToProvider { url: format!("/oidc/start?attempt={key}") }, secret))
}

/// Take before checking the cookie. A failed presentation consumes the attempt too.
pub fn take(
    attempts: &Attempts,
    key: Option<&String>,
    site: &Site,
    browser: Option<Browser>,
    now: Time,
) -> Option<What> {
    let what = attempts.take(key?, site, now).ok()?;
    match &what {
        What::ToProvider { aim, browser: tied } | What::AtProvider { aim, browser: tied, .. }
            if Some(*tied) == browser && aim.current() =>
        {
            Some(what)
        }
        _ => None,
    }
}

/// Never forward the library's errors. They can contain the provider's answer.
pub enum Error {
    Attempt(ApiError),
    Cancelled,
    Failed(&'static str, &'static str),
    Unreachable(&'static str, &'static str, Option<i64>),
}

pub struct Authorization {
    client: Client,
    site: Site,
}

impl Authorization {
    /// Keep nonce and verifier in the one-use attempt. Only its key becomes the state in the URL.
    pub fn authorize(
        self,
        aim: Aim,
        browser: Browser,
        attempts: &Attempts,
        whose: Whose,
        clock: &Clock,
    ) -> Result<String, Error> {
        let nonce = Nonce::new(secrets::secret().map_err(Error::Attempt)?);
        let verifier = PkceCodeVerifier::new(secrets::secret().map_err(Error::Attempt)?);
        let challenge = PkceCodeChallenge::from_code_verifier_sha256(&verifier);
        let (who, when) = (matches!(aim, Aim::Connect { .. } | Aim::Again { .. }), matches!(aim, Aim::Again { .. }));
        let what = What::AtProvider { aim, browser, nonce: nonce.clone(), verifier };
        // Now, and not as of when it was asked: the provider may have taken a while.
        let state = attempts.add(whose, &self.site, what, clock.now()).map_err(Error::Attempt)?;
        let mut to = self
            .client
            .authorize_url(CoreAuthenticationFlow::AuthorizationCode, || CsrfToken::new(state), || nonce)
            .set_pkce_challenge(challenge);
        if who {
            // Not whoever is signed in there anyway: on a computer that others use too that can be somebody else.
            to = to.add_prompt(CoreAuthPrompt::Login).set_max_age(Duration::ZERO);
        }
        if when {
            // Google says when it asked them only to who asks for it like this.
            to = to.add_extra_param("claims", r#"{"id_token":{"auth_time":{"essential":true}}}"#);
        }
        Ok(to.url().0.into())
    }
}

/// One configured issuer. Clones share discovery and key rotation, not attempts.
#[derive(Clone)]
pub struct Protocol<H> {
    issuer: IssuerUrl,
    id: ClientId,
    secret: ClientSecret,
    http: H,
    said: Arc<Mutex<Option<(Time, CoreProviderMetadata)>>>,
}

impl<H: for<'a> AsyncHttpClient<'a, Error = io::Error>> Protocol<H> {
    pub fn new(issuer: IssuerUrl, id: &str, secret: &str, http: H) -> Self {
        Self {
            issuer,
            id: ClientId::new(id.into()),
            secret: ClientSecret::new(secret.into()),
            http,
            said: Default::default(),
        }
    }

    /// To the letter as in `accounts.issuer`.
    pub fn issuer(&self) -> String {
        self.issuer.to_string()
    }

    /// Where it does what, and its keys. Two at once both ask.
    async fn known(&self, now: Time) -> Result<CoreProviderMetadata, Error> {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, known)) = said.filter(|(at, _)| (at.0..at.0 + KEEP).contains(&now.0)) {
            return Ok(known);
        }
        let known =
            CoreProviderMetadata::discover_async(self.issuer.clone(), &self.http).await.map_err(|e| match e {
                DiscoveryError::Request(e) => Error::Unreachable("discovery", no_answer(&e), None),
                DiscoveryError::Response(status, ..) => {
                    Error::Unreachable("discovery", "status", Some(status.as_u16().into()))
                }
                // Such as when it calls itself something else than the setting does.
                DiscoveryError::Validation(_) => Error::Unreachable("discovery", "wrong_issuer", None),
                _ => Error::Unreachable("discovery", "no_answer_of_one", None),
            })?;
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, known.clone()));
        Ok(known)
    }

    /// Asks again the next time.
    fn forget(&self) {
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn client(&self, known: CoreProviderMetadata, site: &Site) -> Result<Client, Error> {
        // Without a word about it the standard has the first one.
        let by_post = known.token_endpoint_auth_methods_supported().is_some_and(|all| {
            !all.contains(&CoreClientAuthMethod::ClientSecretBasic)
                && all.contains(&CoreClientAuthMethod::ClientSecretPost)
        });
        let back = RedirectUrl::new(format!("{}/oidc/callback", site.address()))
            .map_err(|_| Error::Failed("discovery", "own_address"))?;
        let client = CoreClient::from_provider_metadata(known, self.id.clone(), Some(self.secret.clone()));
        let how = if by_post { AuthType::RequestBody } else { AuthType::BasicAuth };
        Ok(client.set_auth_type(how).set_redirect_uri(back))
    }

    /// Discover without committing browser state. The Worker takes its Server turn afterwards.
    pub async fn discover(&self, site: &Site, now: Time) -> Result<Authorization, Error> {
        Ok(Authorization { client: self.client(self.known(now).await?, site)?, site: site.clone() })
    }

    pub async fn authorize(
        &self,
        site: &Site,
        aim: Aim,
        browser: Browser,
        attempts: &Attempts,
        whose: Whose,
        clock: &Clock,
    ) -> Result<String, Error> {
        let ready = self.discover(site, clock.now()).await?;
        ready.authorize(aim, browser, attempts, whose, clock)
    }

    /// After consuming the state and checking the browser, exchange the code and check the signed answer.
    pub async fn check(
        &self,
        site: &Site,
        said: &mut HashMap<String, String>,
        nonce: &Nonce,
        verifier: PkceCodeVerifier,
        now: impl Fn() -> Time,
    ) -> Result<(ProviderIdentity, Option<Time>), Error> {
        if let Some(error) = said.get("error") {
            return Err(match error.as_str() {
                "access_denied" => Error::Cancelled,
                error => Error::Failed("answer", code(error)),
            });
        }
        // Not all say it. Who does means it.
        if said.get("iss").is_some_and(|issuer| *issuer != self.issuer()) {
            return Err(Error::Failed("answer", "wrong_issuer"));
        }
        let given = said.remove("code").ok_or(Error::Failed("answer", "no_code"))?;
        let client = self.client(self.known(now()).await?, site)?;
        let answer = client
            .exchange_code(AuthorizationCode::new(given))
            .map_err(|_| Error::Failed("discovery", "no_token_endpoint"))?
            .set_pkce_verifier(verifier)
            .request_async(&self.http)
            .await
            .map_err(|e| match e {
                RequestTokenError::Request(e) => Error::Unreachable("token", no_answer(&e), None),
                RequestTokenError::ServerResponse(e) => Error::Failed("token", code(e.error().as_ref())),
                // The words of these can have a part of the answer in them.
                RequestTokenError::Parse(..) | RequestTokenError::Other(_) => {
                    Error::Failed("token", "no_answer_of_one")
                }
            })?;
        let token = answer.extra_fields().id_token().ok_or(Error::Failed("id_token", "missing"))?;
        let at = UNIX_EPOCH + Duration::from_millis(u64::try_from(now().0).unwrap_or_default());
        let checks = client.id_token_verifier().set_time_fn(move || at.into());
        let claims = token.claims(&checks, nonce).map_err(|e| {
            // It may have new keys since: the next one who tries asks for them.
            if matches!(e, ClaimsVerificationError::SignatureVerification(_)) {
                self.forget();
            }
            Error::Failed("id_token", wrong(&e))
        })?;
        let subject = claims.subject().to_string();
        if subject.is_empty() || subject.len() > MAX_SUBJECT {
            return Err(Error::Failed("id_token", "wrong_subject"));
        }
        let asked_at = claims.auth_time().map(|at| Time(at.timestamp_millis()));
        Ok((ProviderIdentity { issuer: self.issuer(), subject }, asked_at))
    }
}

/// Why it did not answer.
pub(crate) fn no_answer(e: &io::Error) -> &'static str {
    match e.kind() {
        ErrorKind::TimedOut => "timeout",
        ErrorKind::InvalidData => "tls",
        ErrorKind::NotConnected => "connect",
        ErrorKind::FileTooLarge => "too_large",
        _ => "other",
    }
}

/// The errors of RFC 6749 and of OpenID Connect that a provider can answer with.
pub(crate) const CODES: [&str; 17] = [
    "invalid_request",
    "invalid_client",
    "invalid_grant",
    "invalid_scope",
    "unauthorized_client",
    "unsupported_grant_type",
    "unsupported_response_type",
    "server_error",
    "temporarily_unavailable",
    "interaction_required",
    "login_required",
    "account_selection_required",
    "consent_required",
    "invalid_request_uri",
    "invalid_request_object",
    "request_not_supported",
    "request_uri_not_supported",
];

/// What the provider calls an error, when it is one that moot knows: a browser brings some of them, and could say anything.
fn code(error: &str) -> &'static str {
    CODES.into_iter().find(|one| *one == error).unwrap_or("other")
}

/// What does not fit in an ID token, without anything out of it.
fn wrong(e: &ClaimsVerificationError) -> &'static str {
    match e {
        ClaimsVerificationError::Expired(_) => "expired",
        ClaimsVerificationError::InvalidAudience(_) => "wrong_audience",
        ClaimsVerificationError::InvalidIssuer(_) => "wrong_issuer",
        ClaimsVerificationError::InvalidNonce(_) => "wrong_nonce",
        ClaimsVerificationError::SignatureVerification(_) => "bad_signature",
        _ => "other",
    }
}
