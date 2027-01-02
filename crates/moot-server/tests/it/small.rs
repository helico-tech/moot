//! A small login provider for the tests, which says what it is told to. Those of the program use it too.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::handler::HandlerWithoutStateExt;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use base64::{Engine, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_server::provider::Provider;
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use web_push_native::p256::ecdsa::{Signature, SigningKey, signature::Signer};

pub const SECRET: &str = "not-a-real-secret";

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
    pub key: Arc<Mutex<SigningKey>>,
    /// It takes the secret of moot in the body only.
    by_post: bool,
    given: Arc<Mutex<HashMap<String, Given>>>,
    /// In the place of its page about itself: the status and the body.
    pub broken: Arc<Mutex<Option<(u16, String)>>>,
    pub clock: Arc<Mutex<Option<moot_server::Clock>>>,
    /// Pause the next exchange after accepting its code, without holding up other requests.
    pub pause: Arc<Mutex<Option<Arc<tokio::sync::Barrier>>>>,
}

/// What goes into the ID token, before it is signed.
pub struct Says {
    pub header: Value,
    pub claims: Value,
    /// Signed with another key.
    pub forged: bool,
    /// It gives an ID token at all.
    pub token: bool,
}

pub fn base64(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn key() -> SigningKey {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    SigningKey::from_slice(&bytes).unwrap()
}

impl Small {
    pub async fn start() -> Self {
        Self::start_with(false).await
    }

    pub async fn start_with(by_post: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://localhost:{}", listener.local_addr().unwrap().port());
        let small = Self {
            issuer,
            key: Arc::new(Mutex::new(key())),
            by_post,
            given: Default::default(),
            broken: Default::default(),
            clock: Default::default(),
            pause: Default::default(),
        };
        let it = small.clone();
        let handler = async move |method: Method, uri: Uri, headers: HeaderMap, body: String| {
            let (status, body) = it.serve(&method, &uri, &headers, &body);
            if uri.path() == "/token" {
                let pause = it.pause.lock().unwrap().take();
                if let Some(pause) = pause {
                    pause.wait().await;
                    pause.wait().await;
                }
            }
            (StatusCode::from_u16(status).unwrap(), [("content-type", "application/json"), ("location", "/x")], body)
        };
        tokio::spawn(axum::serve(listener, handler.into_make_service()).into_future());
        small
    }

    /// What moot is told of it.
    pub fn settings(&self) -> Option<Provider> {
        Some(Provider::new(&self.issuer, "moot", SECRET, "Stroopwafel ID").unwrap())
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

    pub fn code(&self, asked: &Url, subject: &str, change: impl FnOnce(&mut Says)) -> String {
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

pub fn said(url: &Url, name: &str) -> String {
    url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap_or_default()
}
