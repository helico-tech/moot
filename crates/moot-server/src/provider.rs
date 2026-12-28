//! Signing in with a login provider: one that speaks OpenID Connect, if the host has set one up. The rules are in contract.md,
//! section 6, "A login provider"; the library is in docs/references/login-provider.md.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use moot_api::{ApiError, Done, ErrorCode, Time, ToProvider};
use openidconnect::core::{
    CoreAuthPrompt, CoreAuthenticationFlow, CoreClient, CoreClientAuthMethod, CoreProviderMetadata,
};
use openidconnect::{
    AsyncHttpClient, AuthType, AuthorizationCode, ClaimsVerificationError, ClientId, ClientSecret, CsrfToken,
    DiscoveryError, EndpointMaybeSet, EndpointNotSet, EndpointSet, HttpRequest, HttpResponse, IssuerUrl, Nonce,
    PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, RequestTokenError,
};
use reqwest::redirect::Policy;

use crate::auth::{self, FRESH, Opening, Way, still_there};
use crate::log::{self, event};
use crate::ops::{Cx, Place, did, invalid, let_in};
use crate::passkeys::{Site, What, Whose};
use crate::questions::Question;
use crate::{Server, Shared, VERSION, store};

/// How long the provider has for one answer.
const PATIENCE: Duration = Duration::from_secs(10);
/// The most bytes of one.
const MOST: usize = 1024 * 1024;
/// How long its addresses and keys are kept.
const KEEP: i64 = 5 * 60_000;
/// The longest path to come back to.
const MAX_PATH: usize = 1000;
/// The longest that the standard allows.
const MAX_SUBJECT: usize = 255;

type Client =
    CoreClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointMaybeSet, EndpointMaybeSet>;

/// The address of a provider, as somebody wrote it: `https://`, or `http://localhost` for a try.
pub fn issuer(text: &str) -> Result<IssuerUrl, String> {
    let is_good = |url: &IssuerUrl| match url.url().scheme() {
        "https" => true,
        scheme => scheme == "http" && url.url().host_str() == Some("localhost"),
    };
    let wrong = || "write it like https://id.example.com".to_string();
    IssuerUrl::new(text.into()).ok().filter(is_good).ok_or_else(wrong)
}

/// What stands on the button, without the space around it.
pub fn name(text: &str) -> Result<String, String> {
    let name = text.trim();
    match name.is_empty() || name.chars().count() > 40 || name.contains(char::is_control) {
        true => Err("use 1 to 40 characters".into()),
        false => Ok(name.into()),
    }
}

/// The settings `oidc_…`. Not `Debug`: it has a secret.
#[derive(Clone)]
pub struct Provider {
    issuer: IssuerUrl,
    id: ClientId,
    secret: ClientSecret,
    name: String,
    http: Http,
    /// What it last said of itself, and when.
    said: Arc<Mutex<Option<(Time, CoreProviderMetadata)>>>,
    sign_ins: Arc<Mutex<SignIns>>,
}

/// The way to the provider and back, before moot looks for the account here.
#[derive(Clone, Copy, Default)]
pub struct SignIns {
    pub begun: i64,
    pub returned: i64,
    pub done: i64,
    pub failed: i64,
    pub last_success: Option<Time>,
    /// Failures on the provider's side since the last good ID token.
    consecutive: i64,
}

impl SignIns {
    pub fn provider_fails(&self) -> bool {
        self.consecutive >= 3
    }
}

impl Provider {
    pub fn new(issuer: &str, id: &str, secret: &str, name: &str) -> Result<Self, String> {
        let (issuer, name) = (self::issuer(issuer)?, self::name(name)?);
        let https = issuer.url().scheme() == "https";
        let http = reqwest::Client::builder()
            .user_agent(format!("moot/{VERSION}"))
            .timeout(PATIENCE)
            .redirect(Policy::none())
            // Also for the addresses that it names itself.
            .https_only(https)
            .build();
        Ok(Self {
            issuer,
            id: ClientId::new(id.into()),
            secret: ClientSecret::new(secret.into()),
            name,
            // A machine without certificates can still serve moot. Report it when somebody tries to sign in.
            http: Http(http.ok()),
            said: Default::default(),
            sign_ins: Default::default(),
        })
    }

    /// To the letter as in `accounts.issuer`.
    pub fn issuer(&self) -> String {
        self.issuer.to_string()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn sign_ins(&self) -> SignIns {
        *self.counts()
    }

    fn counts(&self) -> MutexGuard<'_, SignIns> {
        self.sign_ins.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn success(&self, now: Time) {
        let mut counts = self.counts();
        counts.done += 1;
        counts.last_success = Some(now);
        if counts.provider_fails() {
            event::auth::provider_works_again { failed: counts.consecutive }.log();
        }
        counts.consecutive = 0;
    }

    /// A browser can make up an error in the answer, or bring a code that does not work.
    fn note_failure(&self, step: &'static str, reason: &'static str, status: Option<i64>) {
        let mut counts = self.counts();
        counts.failed += 1;
        if step != "answer" && reason != "invalid_grant" {
            counts.consecutive += 1;
        }
        event::auth::provider_failed { step, reason, status, cause: None }.log();
    }

    fn failed(&self, step: &'static str, reason: &'static str) -> Why {
        self.note_failure(step, reason, None);
        Why::Failed
    }

    fn unreachable(&self, step: &'static str, reason: &'static str, status: Option<i64>) -> Why {
        self.note_failure(step, reason, status);
        Why::Unreachable
    }

    /// Where it does what, and its keys. Two at once both ask.
    async fn known(&self, now: Time) -> Result<CoreProviderMetadata, Why> {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, known)) = said.filter(|(at, _)| (at.0..at.0 + KEEP).contains(&now.0)) {
            return Ok(known);
        }
        let known =
            CoreProviderMetadata::discover_async(self.issuer.clone(), &self.http).await.map_err(|e| match e {
                DiscoveryError::Request(e) => self.unreachable("discovery", no_answer(&e), None),
                DiscoveryError::Response(status, ..) => {
                    self.unreachable("discovery", "status", Some(status.as_u16().into()))
                }
                // Such as when it calls itself something else than the setting does.
                DiscoveryError::Validation(_) => self.unreachable("discovery", "wrong_issuer", None),
                _ => self.unreachable("discovery", "no_answer_of_one", None),
            })?;
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, known.clone()));
        Ok(known)
    }

    /// Asks again the next time.
    fn forget(&self) {
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn client(&self, known: CoreProviderMetadata, site: &Site) -> Result<Client, Why> {
        // Without a word about it the standard has the first one.
        let by_post = known.token_endpoint_auth_methods_supported().is_some_and(|all| {
            !all.contains(&CoreClientAuthMethod::ClientSecretBasic)
                && all.contains(&CoreClientAuthMethod::ClientSecretPost)
        });
        let back = RedirectUrl::new(format!("{}/oidc/callback", site.address()))
            .map_err(|_| self.failed("discovery", "own_address"))?;
        let client = CoreClient::from_provider_metadata(known, self.id.clone(), Some(self.secret.clone()));
        let how = if by_post { AuthType::RequestBody } else { AuthType::BasicAuth };
        Ok(client.set_auth_type(how).set_redirect_uri(back))
    }
}

/// What the library asks with.
#[derive(Clone)]
struct Http(Option<reqwest::Client>);

impl Http {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, io::Error> {
        // Only the kind counts: the words of a library can have an address in them.
        let failed = |e: reqwest::Error| {
            io::Error::from(match log::no_answer(&e) {
                "timeout" => ErrorKind::TimedOut,
                "tls" => ErrorKind::InvalidData,
                "connect" => ErrorKind::NotConnected,
                _ => ErrorKind::Other,
            })
        };
        let client = self.0.as_ref().ok_or(ErrorKind::InvalidData)?;
        let mut res = client.execute(request.try_into().map_err(failed)?).await.map_err(failed)?;
        let mut answer = HttpResponse::default();
        *answer.status_mut() = res.status();
        *answer.headers_mut() = std::mem::take(res.headers_mut());
        while let Some(more) = res.chunk().await.map_err(failed)? {
            if answer.body().len() + more.len() > MOST {
                return Err(ErrorKind::FileTooLarge.into());
            }
            answer.body_mut().extend_from_slice(&more);
        }
        Ok(answer)
    }
}

impl<'a> AsyncHttpClient<'a> for Http {
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, io::Error>> + Send + 'a>>;

    fn call(&'a self, request: HttpRequest) -> Self::Future {
        Box::pin(self.send(request))
    }
}

/// Why it did not answer.
fn no_answer(e: &io::Error) -> &'static str {
    match e.kind() {
        ErrorKind::TimedOut => "timeout",
        ErrorKind::InvalidData => "tls",
        ErrorKind::NotConnected => "connect",
        ErrorKind::FileTooLarge => "too_large",
        _ => "other",
    }
}

/// The one that this server has.
pub fn of(server: &Shared) -> Result<&Provider, ApiError> {
    let none = || ApiError::new(ErrorCode::NotFound, "This server has no login provider.");
    server.provider.as_ref().ok_or_else(none)
}

/// Who somebody is at a provider. Nothing else that it says counts.
#[derive(Clone)]
pub struct Identity {
    pub issuer: String,
    pub subject: String,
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
        token: [u8; 32],
        handle: String,
        name: String,
    },
    /// The account of this session is theirs from now on.
    Connect {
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
    /// The page that they came from.
    fn from(&self) -> String {
        match self {
            Self::SignIn { .. } => "/login".into(),
            Self::Join { workspace, .. } => format!("/{workspace}/invite"),
            Self::Connect { to, .. } | Self::Again { to, .. } => to.clone(),
        }
    }
}

/// Why it did not work, in a word that the page knows: contract.md has the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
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
    fn word(self) -> &'static str {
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

/// moot itself does not let them in. When it broke, that has a line already.
impl From<ApiError> for Why {
    fn from(e: ApiError) -> Self {
        if e.code.status() < 500 {
            event::auth::not_signed_in { with: "provider", reason: e.code.word() }.log();
        }
        Self::Failed
    }
}

impl From<store::Error> for Why {
    fn from(e: store::Error) -> Self {
        ApiError::from(e).into()
    }
}

/// Back to a page, which says why. What a person did there is a line here: the others have theirs.
fn back(page: &str, why: Why) -> String {
    if !matches!(why, Why::Failed | Why::Unreachable) {
        event::auth::not_signed_in { with: "provider", reason: why.word() }.log();
    }
    format!("{page}{}provider={}", if page.contains('?') { '&' } else { '?' }, why.word())
}

/// A path of this server, to come back to. It goes behind the address of the site, so it leads nowhere else.
pub fn path(to: String) -> Result<String, ApiError> {
    let fine = |b: u8| b.is_ascii_graphic() && !b"\\#".contains(&b);
    if to.len() > MAX_PATH || !to.starts_with('/') || to.starts_with("//") || !to.bytes().all(fine) {
        return Err(invalid("Write a path of this server, such as /.").at("to"));
    }
    Ok(to)
}

/// The first step: everything about `aim` has been checked.
pub fn begin(server: &Shared, cx: &Cx, aim: Aim) -> Result<ToProvider, ApiError> {
    let (site, secret) = (cx.site(server)?, auth::secret()?);
    let what = What::ToProvider { aim, browser: auth::hash(&secret) };
    let key = server.attempts.add(Whose::of(cx), site, what, server.clock.now())?;
    cx.browser.tie(&secret);
    Ok(ToProvider { url: format!("/oidc/start?attempt={key}") })
}

/// Whether this is the browser that got the cookie with the attempt.
fn is_ours(cx: &Cx, browser: &[u8; 32]) -> bool {
    cx.browser.tied.as_ref().is_some_and(|secret| auth::hash(secret) == *browser)
}

/// The attempt with this key, and the address that it is for. Whatever comes of it, it is gone.
fn take<'a>(server: &Shared, cx: &'a Cx, key: Option<&String>) -> Option<(&'a Site, What)> {
    let site = cx.browser.site.as_ref()?;
    Some((site, server.attempts.take(key?, site, server.clock.now()).ok()?))
}

/// The second step: where the browser goes, which is the provider when all is well.
pub async fn go(server: &Server, cx: &Cx, said: &HashMap<String, String>) -> String {
    match take(server, cx, said.get("attempt")) {
        Some((site, What::ToProvider { aim, browser })) if is_ours(cx, &browser) => {
            let page = format!("{}{}", site.address(), aim.from());
            ask(server, cx, site, aim, browser).await.unwrap_or_else(|why| back(&page, why))
        }
        _ => back("/login", Why::Late),
    }
}

async fn ask(server: &Server, cx: &Cx, site: &Site, aim: Aim, browser: [u8; 32]) -> Result<String, Why> {
    let now = server.clock.now();
    let provider = of(server)?;
    let client = provider.client(provider.known(now).await?, site)?;
    let (nonce, verifier) = (Nonce::new(auth::secret()?), PkceCodeVerifier::new(auth::secret()?));
    let challenge = PkceCodeChallenge::from_code_verifier_sha256(&verifier);
    let (who, when) = (matches!(aim, Aim::Connect { .. } | Aim::Again { .. }), matches!(aim, Aim::Again { .. }));
    let what = What::AtProvider { aim, browser, nonce: nonce.clone(), verifier };
    // Now, and not as of when it was asked: the provider may have taken a while.
    let state = server.attempts.add(Whose::of(cx), site, what, server.clock.now())?;
    let mut to = client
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
    provider.counts().begun += 1;
    Ok(to.url().0.into())
}

/// The third step: what the provider says counts, or it does not. A page of moot in any case.
pub async fn come_back(server: &Server, cx: &Cx, mut said: HashMap<String, String>) -> String {
    match take(server, cx, said.get("state")) {
        Some((site, What::AtProvider { aim, browser, nonce, verifier })) if is_ours(cx, &browser) => {
            let page = aim.from();
            let to = async {
                let (who, asked_at) = check(server, site, &mut said, &nonce, verifier).await?;
                finish(server, cx, aim, who, asked_at).await
            };
            format!("{}{}", site.address(), to.await.unwrap_or_else(|why| back(&page, why)))
        }
        _ => back("/login", Why::Late),
    }
}

/// Exchanges the code. Who they are there, and when they were last asked.
async fn check(
    server: &Server,
    site: &Site,
    said: &mut HashMap<String, String>,
    nonce: &Nonce,
    verifier: PkceCodeVerifier,
) -> Result<(Identity, Option<Time>), Why> {
    let provider = of(server)?;
    provider.counts().returned += 1;
    if let Some(error) = said.get("error") {
        return Err(match error.as_str() {
            "access_denied" => Why::Cancelled,
            error => provider.failed("answer", code(error)),
        });
    }
    // Not all say it. Who does means it.
    if said.get("iss").is_some_and(|issuer| *issuer != provider.issuer()) {
        return Err(provider.failed("answer", "wrong_issuer"));
    }
    let given = said.remove("code").ok_or_else(|| provider.failed("answer", "no_code"))?;
    let now = server.clock.now();
    let client = provider.client(provider.known(now).await?, site)?;
    let answer = client
        .exchange_code(AuthorizationCode::new(given))
        .map_err(|_| provider.failed("discovery", "no_token_endpoint"))?
        .set_pkce_verifier(verifier)
        .request_async(&provider.http)
        .await
        .map_err(|e| match e {
            RequestTokenError::Request(e) => provider.unreachable("token", no_answer(&e), None),
            RequestTokenError::ServerResponse(e) => provider.failed("token", code(e.error().as_ref())),
            // The words of these can have a part of the answer in them.
            RequestTokenError::Parse(..) | RequestTokenError::Other(_) => provider.failed("token", "no_answer_of_one"),
        })?;
    let token = answer.extra_fields().id_token().ok_or_else(|| provider.failed("id_token", "missing"))?;
    let at = UNIX_EPOCH + Duration::from_millis(u64::try_from(now.0).unwrap_or_default());
    let checks = client.id_token_verifier().set_time_fn(move || at.into());
    let claims = token.claims(&checks, nonce).map_err(|e| {
        // It may have new keys since: the next one who tries asks for them.
        if matches!(e, ClaimsVerificationError::SignatureVerification(_)) {
            provider.forget();
        }
        provider.failed("id_token", wrong(&e))
    })?;
    let subject = claims.subject().to_string();
    if subject.is_empty() || subject.len() > MAX_SUBJECT {
        return Err(provider.failed("id_token", "wrong_subject"));
    }
    provider.success(server.clock.now());
    let asked_at = claims.auth_time().map(|at| Time(at.timestamp_millis()));
    Ok((Identity { issuer: provider.issuer(), subject }, asked_at))
}

/// The errors of RFC 6749 and of OpenID Connect that a provider can answer with.
const CODES: [&str; 17] = [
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

/// Does what they went there for. The path of the page after it.
async fn finish(server: &Server, cx: &Cx, aim: Aim, who: Identity, asked_at: Option<Time>) -> Result<String, Why> {
    match aim {
        Aim::SignIn { to } => match sign_in(server, cx, who, asked_at).await? {
            true => Ok(to),
            false => Err(Why::Unknown),
        },
        Aim::Join { workspace, token, handle, name } => {
            let page = format!("/{workspace}");
            // Who has an account already does not get a second one: the page of the invite then offers to join with that.
            if sign_in(server, cx, who.clone(), asked_at).await? {
                return Ok(format!("{page}/invite"));
            }
            match let_in(&server.at(&workspace), cx, token, (auth::uid()?, handle, name), Way::Provider(who)).await {
                Ok(_) => Ok(format!("{page}/c/general")),
                // It has ended meanwhile: the page says how.
                Err(e) if [ErrorCode::Gone, ErrorCode::NotFound].contains(&e.code) => Ok(format!("{page}/invite")),
                Err(e) => Err(e.into()),
            }
        }
        Aim::Connect { session, to, question } => {
            let (me, now) = (
                cx.asks.account.clone().filter(|me| me.session_id() == Some(session)).ok_or(Why::Late)?,
                server.clock.now(),
            );
            let connected = server.accounts.write(move |tx, _| {
                still_there(tx, &me, now)?;
                if store::account_at(tx, &who)?.is_some_and(|other| other != me.id) {
                    return Ok(false);
                }
                store::connect_to_provider(tx, me.id, &who)?;
                Ok(true)
            });
            if !connected.await? {
                return Err(Why::Taken);
            }
            if let Some(question) = question {
                did(Place::Server(server.clone()), cx, &question, Done {}).await;
            }
            Ok(to)
        }
        Aim::Again { session, to, question } => {
            let me = cx.asks.account.as_ref().filter(|me| me.session_id() == Some(session)).ok_or(Why::Late)?;
            let (id, there) = (me.id, who.clone());
            if server.accounts.read(move |tx| store::account_at(tx, &there)).await? != Some(id) {
                return Err(Why::Other);
            }
            if asked_at.is_none_or(|at| at.0 < server.clock.now().0 - FRESH) {
                return Err(Why::Stale);
            }
            if !sign_in(server, cx, who, asked_at).await? {
                return Err(Why::Other);
            }
            if let Some(link) = question {
                server.questions.change(&link, server.clock.now(), |one| one.proved = Some(session));
            }
            Ok(to)
        }
    }
}

/// Opens a session of whoever this is, or renews the one that the browser has. `false`: nobody here is.
async fn sign_in(server: &Server, cx: &Cx, who: Identity, asked_at: Option<Time>) -> Result<bool, Why> {
    let ((session, opening), sites) = (Opening::of(server, cx)?, server.sites().to_vec());
    let known = server.accounts.write(move |tx, out| {
        let Some(id) = store::account_at(tx, &who)? else { return Ok(None) };
        opening.open_from_provider(tx, out, id, &sites, asked_at)?;
        Ok(Some(id))
    });
    let known = known.await?;
    if let Some(account) = known {
        event::auth::signed_in { account, with: "provider" }.log();
        cx.browser.keep(&session);
    }
    Ok(known.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_machine_that_cannot_build_a_client_reports_tls() {
        let request = HttpRequest::default();
        let error = Http(None).send(request).await.unwrap_err();
        assert_eq!(no_answer(&error), "tls");
    }
}
