//! Signing in with a login provider, contract.md, section 6: a small one in the test, which says what it is told to, and testing.md,
//! section 9.8. What each operation does by itself is in `ops/`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::handler::HandlerWithoutStateExt;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use base64::{Engine, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_server::provider::Provider;
use reqwest::Url;
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use web_push_native::p256::ecdsa::{Signature, SigningKey, signature::Signer};

use crate::server::{Client, Options, TestServer, nothing};
use crate::signing_in::{another, come_in, sign_in, with_link};

const MINUTE: Duration = Duration::from_secs(60);
const SECRET: &str = "not-a-real-secret";
const NAMED: &str = "https://chat.example.com";

/// Settings of one that nobody ever asks.
pub fn nowhere() -> Provider {
    Provider::new("http://localhost:1", "moot", SECRET, "Harbour ID").unwrap()
}

/// What it answers when it is asked for its token, once.
struct Given {
    answer: Value,
    challenge: String,
    back: String,
}

/// A small login provider.
#[derive(Clone)]
pub struct Small {
    pub issuer: String,
    key: Arc<Mutex<SigningKey>>,
    /// It takes the secret of moot in the body only.
    by_post: bool,
    given: Arc<Mutex<HashMap<String, Given>>>,
    /// In the place of its page about itself: the status and the body.
    broken: Arc<Mutex<Option<(u16, String)>>>,
    clock: Arc<Mutex<Option<moot_server::Clock>>>,
}

/// What goes into the ID token, before it is signed.
pub struct Says {
    pub header: Value,
    pub claims: Value,
    /// Signed with another key.
    forged: bool,
    /// It gives an ID token at all.
    token: bool,
}

fn base64(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn key() -> SigningKey {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    SigningKey::from_slice(&bytes).unwrap()
}

impl Small {
    pub async fn start() -> Self {
        Self::start_with(false).await
    }

    async fn start_with(by_post: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://localhost:{}", listener.local_addr().unwrap().port());
        let small = Self {
            issuer,
            key: Arc::new(Mutex::new(key())),
            by_post,
            given: Default::default(),
            broken: Default::default(),
            clock: Default::default(),
        };
        let it = small.clone();
        let handler = async move |method: Method, uri: Uri, headers: HeaderMap, body: String| {
            let (status, body) = it.serve(&method, &uri, &headers, &body);
            (StatusCode::from_u16(status).unwrap(), [("content-type", "application/json"), ("location", "/x")], body)
        };
        tokio::spawn(axum::serve(listener, handler.into_make_service()).into_future());
        small
    }

    /// What moot is told of it.
    pub fn settings(&self) -> Option<Provider> {
        Some(Provider::new(&self.issuer, "moot", SECRET, "Harbour ID").unwrap())
    }

    fn serve(&self, method: &Method, uri: &Uri, headers: &HeaderMap, body: &str) -> (u16, String) {
        let at = |path: &str| format!("{}{path}", self.issuer);
        match (method.as_str(), uri.path()) {
            ("GET", "/.well-known/openid-configuration") => {
                if let Some(broken) = self.broken.lock().unwrap().clone() {
                    return broken;
                }
                let mut about = json!({
                    "issuer": self.issuer, "authorization_endpoint": at("/authorize?tenant=1"),
                    "token_endpoint": at("/token"), "jwks_uri": at("/keys"), "response_types_supported": ["code"],
                    "subject_types_supported": ["public"], "id_token_signing_alg_values_supported": ["ES256"],
                });
                if self.by_post {
                    about["token_endpoint_auth_methods_supported"] = json!(["client_secret_post"]);
                }
                (200, about.to_string())
            }
            ("GET", "/keys") => {
                let point = self.key.lock().unwrap().verifying_key().to_sec1_point(false);
                let (x, y) = (base64(point.x().unwrap()), base64(point.y().unwrap()));
                let key =
                    json!({"kty": "EC", "crv": "P-256", "x": x, "y": y, "kid": "1", "use": "sig", "alg": "ES256"});
                (200, json!({"keys": [key]}).to_string())
            }
            ("POST", "/token") => self.exchange(headers, body),
            _ => (404, "{}".into()),
        }
    }

    /// Checks what a provider checks: the client, the code, once, the way back and the secret of PKCE.
    fn exchange(&self, headers: &HeaderMap, body: &str) -> (u16, String) {
        let said: HashMap<String, String> =
            Url::parse(&format!("http://x/?{body}")).unwrap().query_pairs().into_owned().collect();
        let client = format!("Basic {}", STANDARD.encode(format!("moot:{SECRET}")));
        let fits = match headers.get("authorization") {
            None => {
                self.by_post && said.get("client_id").is_some_and(|id| id == "moot") && said["client_secret"] == SECRET
            }
            Some(basic) => !self.by_post && basic == client.as_str() && !said.contains_key("client_secret"),
        };
        if !fits {
            return (401, json!({"error": "invalid_client"}).to_string());
        }
        let given = self.given.lock().unwrap().remove(&said["code"]);
        match given {
            Some(given)
                if given.back == said["redirect_uri"]
                    && given.challenge == base64(Sha256::digest(&said["code_verifier"])) =>
            {
                (200, given.answer.to_string())
            }
            _ => (400, json!({"error": "invalid_grant", "error_description": "secret words"}).to_string()),
        }
    }

    /// Somebody with this subject signs in at the address that moot sent the browser to: the path that they come back to.
    pub fn sign_in(&self, asked: &Url, subject: &str) -> String {
        self.sign_in_with(asked, subject, |_| {})
    }

    pub fn sign_in_with(&self, asked: &Url, subject: &str, change: impl FnOnce(&mut Says)) -> String {
        let (state, code) = (said(asked, "state"), self.code(asked, subject, change));
        format!("/oidc/callback?code={code}&state={state}")
    }

    fn code(&self, asked: &Url, subject: &str, change: impl FnOnce(&mut Says)) -> String {
        let now = self.clock.lock().unwrap().as_ref().unwrap().now().0 / 1000;
        let mut says = Says {
            header: json!({"alg": "ES256", "kid": "1", "typ": "JWT"}),
            claims: json!({
                "iss": self.issuer, "sub": subject, "aud": "moot", "iat": now, "exp": now + 300, "auth_time": now,
                "nonce": said(asked, "nonce"),
            }),
            forged: false,
            token: true,
        };
        change(&mut says);
        let body = format!("{}.{}", base64(says.header.to_string()), base64(says.claims.to_string()));
        let with = if says.forged { key() } else { self.key.lock().unwrap().clone() };
        let signature: Signature = with.sign(body.as_bytes());
        let signature = if says.header["alg"] == "none" { String::new() } else { base64(signature.to_bytes()) };
        let mut answer = json!({"access_token": "nothing", "token_type": "Bearer", "expires_in": 60});
        if says.token {
            answer["id_token"] = json!(format!("{body}.{signature}"));
        }
        let code = base64(key().to_bytes());
        let given = Given { answer, challenge: said(asked, "code_challenge"), back: said(asked, "redirect_uri") };
        self.given.lock().unwrap().insert(code.clone(), given);
        code
    }
}

fn said(url: &Url, name: &str) -> String {
    url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// A server that has it as its login provider.
pub async fn server() -> (TestServer, Small) {
    server_with(Options::default()).await
}

async fn server_with(options: Options) -> (TestServer, Small) {
    server_at(Small::start().await, options).await
}

async fn server_at(small: Small, options: Options) -> (TestServer, Small) {
    let s = TestServer::with(Options { provider: small.settings(), ..options }).await;
    *small.clock.lock().unwrap() = Some(s.clock().clone());
    (s, small)
}

/// The same browser with the cookies of an answer, on a page of moot.
fn keep(client: &Client, headers: &HeaderMap) -> Client {
    let mut all: Vec<_> = client.has("cookie").unwrap_or_default().split("; ").map(str::to_string).collect();
    for new in headers.get_all("set-cookie") {
        let new = new.to_str().unwrap().split(';').next().unwrap();
        let name = new.split_once('=').unwrap().0;
        all.retain(|old| !old.starts_with(&format!("{name}=")) && !old.is_empty());
        all.push(new.into());
    }
    client.clone().with("cookie", &all.join("; ")).with("sec-fetch-site", "same-origin")
}

/// Where a `GET` sends this browser, and the browser after it. It comes from another site, as a browser says when it does.
async fn follow(client: &Client, path: &str) -> (String, Client) {
    let asks = client.clone().with("sec-fetch-site", "cross-site").request(Method::GET, path).build().unwrap();
    let browser = reqwest::Client::builder().redirect(Policy::none()).build().unwrap();
    let res = browser.execute(asks).await.unwrap();
    assert_eq!((res.status().as_u16(), res.headers()["cache-control"].to_str().unwrap()), (303, "no-store"), "{path}");
    (res.headers()["location"].to_str().unwrap().to_string(), keep(client, res.headers()))
}

/// The first step: `/oidc/start?attempt=…`, and the browser that may go there.
async fn begin(client: &Client, op: &str, input: Value) -> (String, Client) {
    let res = client.raw(client.request(Method::POST, &client.path(op)).json(&input)).await;
    let headers = res.headers().clone();
    let body: Value = res.json().await.unwrap();
    let url = body["url"].as_str().unwrap_or_else(|| panic!("{op}: {body}"));
    assert!(url.starts_with("/oidc/start?attempt="), "{url}");
    (url.into(), keep(client, &headers))
}

/// The first two steps: where at the provider the browser is now.
pub async fn go(client: &Client, op: &str, input: Value) -> (Url, Client) {
    let (start, client) = begin(client, op, input).await;
    let (at, client) = follow(&client, &start).await;
    (Url::parse(&at).unwrap(), client)
}

/// The path of the page at which the browser ends, and the browser. `id` is right only when it was right before.
pub async fn come_back(client: &Client, path: &str) -> (String, Client) {
    let (to, client) = follow(client, path).await;
    let host = client.header("host");
    let site = format!("{}://{host}/", if host.starts_with("localhost") { "http" } else { "https" });
    (to.strip_prefix(&site).map_or(to.clone(), |path| format!("/{path}")), client)
}

/// The whole way.
pub async fn through(small: &Small, client: &Client, op: &str, input: Value, subject: &str) -> (String, Client) {
    let (at, client) = go(client, op, input).await;
    come_back(&client, &small.sign_in(&at, subject)).await
}

/// Somebody new, who has this account at the provider and no passkey.
pub async fn new_person(s: &TestServer, small: &Small, handle: &str, subject: &str) -> Client {
    let token = s.owner().invite(nothing()).await;
    let input = json!({"token": token, "handle": handle, "name": handle});
    let (to, client) = through(small, &s.nobody(), "invite.use_provider", input, subject).await;
    assert_eq!(to, "/test/c/general");
    client
}

async fn who(client: &Client) -> Value {
    client.call("account.show", nothing()).await["account"]["handle"].clone()
}

/// How many sessions, accounts and connected accounts there are.
async fn count(s: &TestServer) -> Value {
    let sql = "SELECT json_array((SELECT count(*) FROM sessions), count(*), count(issuer)) FROM accounts";
    s.ask_server(sql).await
}

#[tokio::test]
async fn somebody_joins_and_signs_in() {
    for url in [None, Some(NAMED)] {
        let (s, small) = server_with(Options { url: url.map(str::to_string), ..Default::default() }).await;
        let host = if url.is_some() { "chat.example.com".to_string() } else { s.nobody().header("host").into() };
        let browser = s.nobody().with("host", &host);
        assert_eq!(browser.call("server.info", nothing()).await["provider"], "Harbour ID");
        let token = s.owner().invite(nothing()).await;
        let mut events = s.owner().events().await;

        let input = json!({"token": token, "handle": "Cara", "name": "Cara de Vries"});
        let (at, there) = go(&browser, "invite.use_provider", input).await;
        // What the provider gets to see, and nothing of what was typed or of the invite.
        assert!(at.as_str().starts_with(&format!("{}/authorize?tenant=1&", small.issuer)), "{at}");
        let site = if url.is_some() { NAMED.to_string() } else { format!("http://{host}") };
        for (name, value) in [
            ("response_type", "code"),
            ("client_id", "moot"),
            ("scope", "openid"),
            ("redirect_uri", &format!("{site}/oidc/callback")),
            ("code_challenge_method", "S256"),
            ("prompt", ""),
        ] {
            assert_eq!(said(&at, name), value, "{name}");
        }
        for name in ["state", "nonce", "code_challenge"] {
            assert_eq!(said(&at, name).len(), 43, "{name}");
        }
        assert!(!at.as_str().contains(&token) && !at.as_str().to_lowercase().contains("cara"));

        let (to, cara) = come_back(&there, &small.sign_in(&at, "7")).await;
        assert_eq!((to.as_str(), who(&cara).await), ("/test/c/general", json!("cara")));
        let heard = events.up_to_now().await;
        assert_eq!(crate::ops::types(&heard), ["user.created", "member.joined"]);
        let kept = json!([small.issuer, "7", 0]);
        let sql = "SELECT json_array(issuer, subject, server_admin) FROM accounts WHERE handle = 'cara'";
        assert_eq!(s.ask_server(sql).await, kept);

        // And again, in a new browser, to where they were going.
        let (to, again) = through(&small, &browser, "auth.use_provider", json!({"to": "/test/c/1?m=2"}), "7").await;
        assert_eq!((to.as_str(), who(&again).await), ("/test/c/1?m=2", json!("cara")));
        assert_eq!(through(&small, &browser, "auth.use_provider", nothing(), "7").await.0, "/");
        // In the browser that they are signed in with already, it is the same session with another secret.
        let before = count(&s).await;
        let (_, renewed) = through(&small, &again, "auth.use_provider", nothing(), "7").await;
        assert_eq!(count(&s).await, before);
        assert_eq!(again.fails("account.show", nothing()).await.status, 401);
        assert_eq!(who(&renewed).await, "cara");
    }
}

/// The cookie is one that no other site and no script can use.
#[tokio::test]
async fn the_cookie_of_the_way() {
    for (url, host, starts, ends) in [
        (None, None, "moot_oidc_{port}=", "; Path=/; HttpOnly; SameSite=Lax; Max-Age=300"),
        (
            Some(NAMED.to_string()),
            Some("chat.example.com"),
            "__Host-moot_oidc=",
            "; Path=/; HttpOnly; SameSite=Lax; Max-Age=300; Secure",
        ),
    ] {
        let (s, _) = server_with(Options { url, ..Default::default() }).await;
        let browser = host.map_or(s.nobody(), |host| s.nobody().with("host", host));
        let request = browser.request(Method::POST, "/api/v1/auth.use_provider").json(&nothing());
        let res = browser.raw(request).await;
        let cookie = res.headers()["set-cookie"].to_str().unwrap().to_string();
        let starts = starts.replace("{port}", &s.addr.port().to_string());
        assert!(cookie.starts_with(&starts) && cookie.ends_with(ends), "{cookie}");
        // It is not that of the attempt: who sees the address of the way has not got the way.
        let body: Value = res.json().await.unwrap();
        assert!(!body["url"].as_str().unwrap().contains(&cookie[starts.len()..starts.len() + 43]));
    }
}

#[tokio::test]
async fn an_account_there_is_no_way_in() {
    let (s, small) = server().await;
    let ada = s.member("ada").await;
    let cara = new_person(&s, &small, "cara", "7").await;
    let before = count(&s).await;
    // Everything that could name somebody here, and another subject.
    let (at, browser) = go(&s.nobody(), "auth.use_provider", nothing()).await;
    let back = small.sign_in_with(&at, "8", |says| {
        for (key, value) in [
            ("email", json!("cara@example.com")),
            ("email_verified", json!(true)),
            ("preferred_username", json!("cara")),
            ("name", json!("cara")),
            ("groups", json!(["owners"])),
        ] {
            says.claims[key] = value;
        }
    });
    let (to, stranger) = come_back(&browser, &back).await;
    assert_eq!(to, "/login?provider=unknown");
    assert_eq!(stranger.fails("account.show", nothing()).await.status, 401);
    assert_eq!(count(&s).await, before);

    // The host has changed the provider: another one can have the same subjects.
    let other = Small::start().await;
    *other.clock.lock().unwrap() = Some(s.clock().clone());
    let options = Options { provider: other.settings(), ..Default::default() };
    let s = TestServer::on(s.stop().await, options).await;
    let to = through(&other, &s.nobody(), "auth.use_provider", nothing(), "7").await.0;
    assert_eq!(to, "/login?provider=unknown");
    drop((ada, cara));
}

type Change = (&'static str, fn(&mut Says));

const CHANGES: [Change; 13] = [
    ("another nonce", |says| says.claims["nonce"] = json!("A".repeat(43))),
    ("no nonce", |says| says.claims["nonce"] = json!(null)),
    ("another issuer", |says| says.claims["iss"] = json!("https://id.example.org")),
    ("for another client", |says| says.claims["aud"] = json!("another")),
    ("for another client too", |says| says.claims["aud"] = json!(["moot", "another"])),
    ("expired", |says| says.claims["exp"] = json!(says.claims["iat"].as_i64().unwrap() - 1)),
    ("signed with another key", |says| says.forged = true),
    ("not signed", |says| says.header = json!({"alg": "none"})),
    ("signed in another way", |says| says.header["alg"] = json!("HS256")),
    ("with a key that it does not have", |says| says.header["kid"] = json!("2")),
    ("without a subject", |says| says.claims["sub"] = json!("")),
    ("with a subject that is too long", |says| says.claims["sub"] = json!("7".repeat(256))),
    ("without an ID token", |says| says.token = false),
];

#[tokio::test]
async fn an_answer_that_does_not_fit_lets_nobody_in() {
    let (s, small) = server().await;
    new_person(&s, &small, "cara", "7").await;
    let token = s.owner().invite(nothing()).await;
    let ada = s.member("ada").await;
    let before = count(&s).await;
    let (join, account) =
        (json!({"token": token, "handle": "ben", "name": "Ben"}), json!({"to": "/test/settings/account"}));
    let ways = [
        (s.nobody(), "auth.use_provider", nothing(), "7", "/login"),
        (s.nobody(), "invite.use_provider", join.clone(), "9", "/test/invite"),
        (ada, "provider.start", account, "9", "/test/settings/account"),
    ];
    for (what, change) in CHANGES {
        for (client, op, input, subject, page) in &ways {
            println!("{what}, {op}"); // shown when it fails
            let (at, browser) = go(client, op, input.clone()).await;
            let back = small.sign_in_with(&at, subject, change);
            assert_eq!(come_back(&browser, &back).await.0, format!("{page}?provider=failed"));
            // And there is no second try.
            assert_eq!(come_back(&browser, &back).await.0, "/login?provider=late");
        }
    }
    // The provider said no, or something else than a code.
    for (answer, why) in [
        ("error=access_denied", "cancelled"),
        ("error=invalid_scope", "failed"),
        ("error=%0Aa%20line%20of%20its%20own", "failed"),
        ("code=nothing", "failed"),
        ("", "failed"),
    ] {
        let (at, browser) = go(&s.nobody(), "invite.use_provider", join.clone()).await;
        let back = format!("/oidc/callback?state={}&{answer}", said(&at, "state"));
        assert_eq!(come_back(&browser, &back).await.0, format!("/test/invite?provider={why}"), "{answer}");
    }
    // Beside the code, who gave it.
    for (issuer, page) in [("https://id.example.org", "/login?provider=failed"), (small.issuer.as_str(), "/")] {
        let (at, browser) = go(&s.nobody(), "auth.use_provider", nothing()).await;
        let mut back = Url::parse(&format!("http://x{}", small.sign_in(&at, "7"))).unwrap();
        back.query_pairs_mut().append_pair("iss", issuer);
        let back = format!("{}?{}", back.path(), back.query().unwrap());
        assert_eq!(come_back(&browser, &back).await.0, page);
    }
    // Only the last one of them came in.
    let after = count(&s).await;
    assert_eq!((after[0].as_i64(), &after[1], &after[2]), (before[0].as_i64().map(|n| n + 1), &before[1], &before[2]));
}

#[tokio::test]
async fn an_answer_is_for_one_browser_and_for_once() {
    let (s, small) = server().await;
    let cara = new_person(&s, &small, "cara", "7").await;
    let (late, before) = ("/login?provider=late", count(&s).await);
    let (nobody, use_it) = (s.nobody(), "auth.use_provider");

    // In another browser: without a cookie, with the one of an attempt of its own, and in the one that is Cara's already.
    for other in [nobody.clone(), go(&nobody, use_it, nothing()).await.1, cara.clone()] {
        let (at, browser) = go(&nobody, use_it, nothing()).await;
        let back = small.sign_in(&at, "7");
        assert_eq!(come_back(&other, &back).await.0, late);
        assert_eq!(come_back(&browser, &back).await.0, late, "the attempt is still there");
    }
    // The first half in another browser.
    let (start, browser) = begin(&nobody, use_it, nothing()).await;
    assert_eq!(come_back(&nobody, &start).await.0, late);
    assert_eq!(come_back(&browser, &start).await.0, late);
    // Another state, none, and the key of the one for the other.
    let (at, browser) = go(&nobody, use_it, nothing()).await;
    let (code, state) = (small.code(&at, "7", |_| {}), said(&at, "state"));
    for back in
        ["/oidc/callback", "/oidc/callback?state=", "/oidc/callback?state=%ff", "/oidc/start", "/oidc/start?attempt=x"]
    {
        assert_eq!(come_back(&browser, back).await.0, late, "{back}");
    }
    let wrong = format!("/oidc/callback?code={code}&state={}", "A".repeat(43));
    assert_eq!(come_back(&browser, &wrong).await.0, late);
    assert_eq!(come_back(&browser, &format!("/oidc/start?attempt={state}")).await.0, late);
    let (start, browser) = begin(&nobody, use_it, nothing()).await;
    let key = start.split_once('=').unwrap().1;
    assert_eq!(come_back(&browser, &format!("/oidc/callback?code={code}&state={key}")).await.0, late);
    // To a passkey it is none either.
    let (start, browser) = begin(&nobody, use_it, nothing()).await;
    let input = json!({"attempt": start.split_once('=').unwrap().1, "credential": {}});
    assert_eq!(browser.fails("auth.finish", input).await.message, "That took too long. Try again.");
    // At another address of moot, and at one that is not.
    let (at, browser) = go(&nobody, use_it, nothing()).await;
    let back = small.sign_in(&at, "7");
    assert_eq!(come_back(&browser.clone().with("host", "chat.example.org"), &back).await.0, late);
    assert_eq!(come_back(&browser, &back).await.0, "/", "it was used up there");
    let before = json!([before[0].as_i64().unwrap() + 1, before[1], before[2]]);
    // Twice, also at the same moment.
    assert_eq!(come_back(&browser, &back).await.0, late);
    let (at, browser) = go(&nobody, use_it, nothing()).await;
    let back = small.sign_in(&at, "7");
    let both = tokio::join!(come_back(&browser, &back), come_back(&browser, &back));
    let mut both = [both.0.0, both.1.0];
    both.sort();
    assert_eq!(both, ["/", late]);
    // After five minutes, of either half.
    let (at, browser) = go(&nobody, use_it, nothing()).await;
    let (start, other) = begin(&nobody, use_it, nothing()).await;
    s.clock().advance(5 * MINUTE);
    assert_eq!(come_back(&browser, &small.sign_in(&at, "7")).await.0, late);
    assert_eq!(come_back(&other, &start).await.0, late);
    assert_eq!(count(&s).await, json!([before[0].as_i64().unwrap() + 1, before[1], before[2]]));

    // Without a provider there is nothing.
    let s = TestServer::start().await;
    for path in ["/oidc/start?attempt=x", "/oidc/callback?state=x&code=x"] {
        assert_eq!(s.nobody().raw(s.nobody().request(Method::GET, path)).await.status(), 404);
    }
}

#[tokio::test]
async fn a_provider_that_is_down_is_in_nobodys_way() {
    let small = Small::start().await;
    let other = Small::start().await.issuer;
    let about = |issuer: &str| json!({"issuer": issuer, "authorization_endpoint": issuer, "jwks_uri": issuer});
    for (status, body) in [
        (500, "{}".to_string()),
        (302, "{}".into()),
        (200, "<html>".into()),
        (200, " ".repeat(2 << 20)),
        (200, about(&other).to_string()),
    ] {
        *small.broken.lock().unwrap() = Some((status, body));
        let s = TestServer::with(Options { provider: small.settings(), ..Default::default() }).await;
        let (start, browser) = begin(&s.nobody(), "auth.use_provider", nothing()).await;
        assert_eq!(come_back(&browser, &start).await.0, "/login?provider=unreachable", "{status}");
        let (key, _, _) = another(&s.member("ada").await, "Mine").await;
        sign_in(&s.nobody(), &key).await;
    }
    // Nobody is there, at the start of moot either.
    let s = TestServer::with(Options { provider: Some(nowhere()), ..Default::default() }).await;
    let (start, browser) = begin(&s.nobody(), "auth.use_provider", nothing()).await;
    let since = Instant::now();
    assert_eq!(come_back(&browser, &start).await.0, "/login?provider=unreachable");
    assert!(since.elapsed() < Duration::from_secs(5));

    // It comes back, and what it said of itself is good for five minutes.
    *small.broken.lock().unwrap() = None;
    let (s, small) = (TestServer::with(Options { provider: small.settings(), ..Default::default() }).await, small);
    *small.clock.lock().unwrap() = Some(s.clock().clone());
    new_person(&s, &small, "cara", "7").await;
    *small.broken.lock().unwrap() = Some((500, "{}".into()));
    s.clock().advance(4 * MINUTE);
    assert_eq!(through(&small, &s.nobody(), "auth.use_provider", nothing(), "7").await.0, "/");
    s.clock().advance(MINUTE);
    let (start, browser) = begin(&s.nobody(), "auth.use_provider", nothing()).await;
    assert_eq!(come_back(&browser, &start).await.0, "/login?provider=unreachable");
}

/// Whoever comes first after it hears that it did not work, and the next one is in: not after the five minutes.
#[tokio::test]
async fn a_provider_with_a_new_key() {
    let (s, small) = server().await;
    new_person(&s, &small, "cara", "7").await;
    *small.key.lock().unwrap() = key();
    let sign_in = async || through(&small, &s.nobody(), "auth.use_provider", nothing(), "7").await.0;
    assert_eq!(sign_in().await, "/login?provider=failed");
    assert_eq!(sign_in().await, "/");
}

#[tokio::test]
async fn a_provider_that_takes_the_secret_in_the_body() {
    let (s, small) = server_at(Small::start_with(true).await, Options::default()).await;
    new_person(&s, &small, "cara", "7").await;
}

#[tokio::test]
async fn an_invite_can_end_on_the_way() {
    let (s, small) = server().await;
    let cara = new_person(&s, &small, "cara", "7").await;
    let olga = s.owner();
    let before = count(&s).await;
    let token = olga.invite(nothing()).await;
    let input = json!({"token": token, "handle": "ben", "name": "Ben"});

    // Somebody else takes the handle.
    let (at, browser) = go(&s.nobody(), "invite.use_provider", input.clone()).await;
    cara.call("account.update", json!({"handle": "ben"})).await;
    assert_eq!(come_back(&browser, &small.sign_in(&at, "8")).await.0, "/test/invite?provider=failed");
    cara.call("account.update", json!({"handle": "cara"})).await;
    // It is kept for her now, so he wants another one.
    let input = json!({"token": token, "handle": "benny", "name": "Ben"});
    // Whoever is connected with an account comes in with that, and gets no second one.
    let (to, again) = through(&small, &s.nobody(), "invite.use_provider", input.clone(), "7").await;
    assert_eq!((to.as_str(), who(&again).await), ("/test/invite", json!("cara")));
    // The invite is cancelled: its page says so.
    let (at, browser) = go(&s.nobody(), "invite.use_provider", input).await;
    let id = olga.call("invite.list", nothing()).await["items"][0]["id"].clone();
    olga.call("invite.revoke", json!({"invite_id": id})).await;
    assert_eq!(come_back(&browser, &small.sign_in(&at, "8")).await.0, "/test/invite");
    assert_eq!(count(&s).await, json!([before[0].as_i64().unwrap() + 1, before[1], before[2]]));
}

fn asks_for(e: crate::server::ApiError, prove: &str) {
    let text = match prove {
        "passkey" => "Use your passkey again to do this.",
        _ => "Sign in with Harbour ID again to do this.",
    };
    assert_eq!(
        (e.status, e.code.as_str(), e.message.as_str(), e.field, e.prove.as_deref()),
        (403, "needs_person", text, None, Some(prove))
    );
}

/// What `provider.again` asks for, and what counts as an answer.
#[tokio::test]
async fn a_fresh_session_needs_the_provider_again() {
    let (s, small) = server().await;
    let cara = new_person(&s, &small, "cara", "7").await;
    new_person(&s, &small, "dan", "8").await;
    let (link, page) = ("account.sign_in_link", json!({"to": "/test/settings/account"}));
    // Just made, so there is nobody else yet who could have it.
    cara.call(link, nothing()).await;
    s.clock().advance(11 * MINUTE);
    asks_for(cara.fails(link, nothing()).await, "provider");
    asks_for(cara.fails("passkey.start", nothing()).await, "provider");
    asks_for(cara.fails("token.create", json!({"name": "x"})).await, "provider");

    let (at, browser) = go(&cara, "provider.again", page.clone()).await;
    assert_eq!((said(&at, "prompt").as_str(), said(&at, "max_age").as_str()), ("login", "0"));
    assert_eq!(said(&at, "claims"), r#"{"id_token":{"auth_time":{"essential":true}}}"#);
    // Somebody else there.
    let (to, browser) = come_back(&browser, &small.sign_in(&at, "8")).await;
    assert_eq!((to.as_str(), who(&browser).await), ("/test/settings/account?provider=other", json!("cara")));
    // It does not say when, or that it was long ago: somebody pressed on in a browser that was signed in there.
    let old: fn(&mut Says) = |says| says.claims["auth_time"] = json!(says.claims["iat"].as_i64().unwrap() - 660);
    let none: fn(&mut Says) = |says| says.claims["auth_time"] = json!(null);
    for change in [old, none] {
        let (at, browser) = go(&cara, "provider.again", page.clone()).await;
        let (to, browser) = come_back(&browser, &small.sign_in_with(&at, "7", change)).await;
        assert_eq!(to, "/test/settings/account?provider=stale");
        asks_for(browser.fails(link, nothing()).await, "provider");
        // Nor does signing in like that.
        let (at, browser) = go(&s.nobody(), "auth.use_provider", nothing()).await;
        let (to, browser) = come_back(&browser, &small.sign_in_with(&at, "7", change)).await;
        assert_eq!(to, "/");
        asks_for(browser.fails(link, nothing()).await, "provider");
    }
    // In another session than the one that asked: of the same person too.
    let (at, there) = go(&cara, "provider.again", page.clone()).await;
    let tie = there.header("cookie").split("; ").find(|c| c.starts_with("moot_oidc_")).unwrap().to_string();
    let other = through(&small, &s.nobody(), "auth.use_provider", nothing(), "7").await.1;
    let session = other.header("cookie").split("; ").find(|c| c.starts_with("moot_session_")).unwrap().to_string();
    let (to, _) = come_back(&other.with("cookie", &format!("{session}; {tie}")), &small.sign_in(&at, "7")).await;
    assert_eq!(to, "/test/settings/account?provider=late");

    // The right one. The old cookie is worth nothing then, and what is in the future is now.
    let (at, browser) = go(&cara, "provider.again", page.clone()).await;
    let ahead = small.sign_in_with(&at, "7", |says| {
        says.claims["auth_time"] = json!(says.claims["iat"].as_i64().unwrap() + 86_400);
    });
    let (to, fresh) = come_back(&browser, &ahead).await;
    assert_eq!(to, "/test/settings/account");
    assert_eq!(cara.fails(link, nothing()).await.status, 401);
    fresh.call(link, nothing()).await;
    s.clock().advance(11 * MINUTE);
    asks_for(fresh.fails(link, nothing()).await, "provider");

    // With a passkey it is the passkey that counts, however somebody came in.
    let mut of_cara = cara.clone();
    of_cara.account = s.ask_server("SELECT json(id) FROM accounts WHERE handle = 'cara'").await.as_i64().unwrap();
    let by_link = with_link(&s, &s.nobody(), &of_cara).await;
    let (key, _, _) = another(&by_link, "Mine").await;
    let (_, browser) = through(&small, &s.nobody(), "auth.use_provider", nothing(), "7").await;
    asks_for(browser.fails("passkey.start", nothing()).await, "passkey");
    asks_for(browser.fails("provider.again", nothing()).await, "passkey");
    asks_for(browser.fails("provider.disconnect", nothing()).await, "passkey");
    sign_in(&browser, &key).await.call("passkey.start", nothing()).await;
}

/// The host takes the provider away, or names another one: nobody can tell any more where a session without a passkey came from.
#[tokio::test]
async fn a_session_of_an_earlier_provider_is_not_fresh_for_ever() {
    let (mut s, small) = server().await;
    let mut cara = new_person(&s, &small, "cara", "7").await;
    cara.account = s.ask_server("SELECT json(id) FROM accounts WHERE handle = 'cara'").await.as_i64().unwrap();
    let ada = with_link(&s, &s.nobody(), &s.member("ada").await).await;
    s.clock().advance(11 * MINUTE);
    let link = "account.sign_in_link";
    asks_for(cara.fails(link, nothing()).await, "provider");
    for provider in [None, Some(nowhere())] {
        s = s.restart_with(|options| options.provider = provider).await;
        for (op, input) in [(link, nothing()), ("passkey.start", nothing()), ("token.create", json!({"name": "x"}))] {
            let e = cara.fails(op, input).await;
            let text = "Ask a server admin for a sign-in link to do this.";
            assert_eq!(
                (e.status, e.code.as_str(), e.message.as_str(), e.field),
                (403, "forbidden", text, None),
                "{op}"
            );
        }
        // With such a link they can, for ten minutes. Who came in with one and was never connected still can.
        with_link(&s, &s.nobody(), &cara).await.call("passkey.start", nothing()).await;
        ada.call("passkey.start", nothing()).await;
    }
}

#[tokio::test]
async fn connecting_is_for_the_session_that_began() {
    let (s, small) = server().await;
    new_person(&s, &small, "cara", "7").await;
    let (ada, page) = (s.member("ada").await, json!({"to": "/test/settings/account"}));
    let before = count(&s).await[2].clone();

    // Somebody there who is somebody else here.
    let (to, _) = through(&small, &ada, "provider.start", page.clone(), "7").await;
    assert_eq!(to, "/test/settings/account?provider=taken");
    // It ended meanwhile, or somebody else signed in to this browser.
    let ben = s.member("ben").await;
    for op in ["auth.logout", "auth.use_link"] {
        let mine = ada.with_session().await;
        let (at, browser) = go(&mine, "provider.start", page.clone()).await;
        let same = browser.clone();
        let browser = match op {
            "auth.logout" => {
                same.call(op, nothing()).await;
                browser
            }
            _ => {
                let theirs = with_link(&s, &same, &ben).await;
                let tie = browser.header("cookie").split("; ").find(|c| c.starts_with("moot_oidc_")).unwrap();
                theirs.clone().with("cookie", &format!("{}; {tie}", theirs.header("cookie")))
            }
        };
        let (to, _) = come_back(&browser, &small.sign_in(&at, "9")).await;
        assert_eq!(to, "/test/settings/account?provider=late", "{op}");
    }
    assert_eq!(count(&s).await[2], before);

    // An earlier provider is forgotten.
    s.server
        .accounts
        .write(|tx, _| {
            Ok(tx.execute("UPDATE accounts SET issuer = 'https://old', subject = '9' WHERE handle = 'ada'", [])?)
        })
        .await
        .unwrap();
    assert_eq!(ada.call("account.show", nothing()).await["connected"], false);
    assert_eq!(through(&small, &ada, "provider.start", page, "9").await.0, "/test/settings/account");
    assert_eq!(ada.call("account.show", nothing()).await["connected"], true);
    assert_eq!(who(&through(&small, &s.nobody(), "auth.use_provider", nothing(), "9").await.1).await, "ada");
}

/// Of the secrets nothing is on the disk. The log is looked at in the browser's test of this.
#[tokio::test]
async fn nothing_secret_is_kept() {
    let (s, small) = server().await;
    let token = s.owner().invite(nothing()).await;
    let input = json!({"token": token, "handle": "cara", "name": "Cara"});
    let (at, browser) = go(&s.nobody(), "invite.use_provider", input).await;
    let back = small.sign_in_with(&at, "7", |says| says.claims["email"] = json!("cara@example.com"));
    let (_, cara) = come_back(&browser, &back).await;
    let code = back.split(['=', '&']).nth(1).unwrap().to_string();
    let mut secrets = vec![SECRET.to_string(), code, said(&at, "state"), said(&at, "nonce"), "cara@example.com".into()];
    secrets.extend(cara.header("cookie").split("; ").map(|cookie| cookie.split_once('=').unwrap().1.to_string()));
    assert_eq!(secrets.len(), 7);
    let mut looked = 0;
    for file in std::fs::read_dir(s.dir()).unwrap().map(|file| file.unwrap().path()).filter(|path| path.is_file()) {
        let bytes = std::fs::read(&file).unwrap();
        looked += usize::from(bytes.windows(4).any(|part| part == b"cara"));
        for secret in &secrets {
            assert!(
                !bytes.windows(secret.len()).any(|part| part == secret.as_bytes()),
                "{secret} in {}",
                file.display()
            );
        }
    }
    assert!(looked > 0, "the account is in none of the files that were looked at");
}

#[test]
fn what_a_host_can_write() {
    let of = |issuer: &str, name: &str| Provider::new(issuer, "moot", SECRET, name);
    for issuer in ["https://id.example.com", "https://id.example.com/realms/a/", "http://localhost:8080/x"] {
        assert_eq!(of(issuer, " Harbour ID ").unwrap().issuer(), issuer);
    }
    for issuer in ["id.example.com", "http://id.example.com", "http://localhost.example.com", "ftp://localhost", ""] {
        let e = of(issuer, "Harbour ID").err().unwrap();
        assert_eq!(e, "MOOT_OIDC_ISSUER: write it like https://id.example.com", "{issuer}");
    }
    for name in ["é".repeat(41), "a\nb".into()] {
        assert_eq!(of("https://id.example.com", &name).err().unwrap(), "MOOT_OIDC_NAME: use at most 40 characters.");
    }
    assert_eq!(of("https://id.example.com", &format!(" {} ", "é".repeat(40))).unwrap().name(), "é".repeat(40));
}

/// Whoever set the server up and has a passkey: for tests of one operation.
pub async fn with_a_passkey(s: &TestServer, handle: &str) -> Client {
    let token = s.owner().invite(nothing()).await;
    come_in(&s.nobody(), "invite", json!({"token": token, "handle": handle, "name": handle})).await.1
}
