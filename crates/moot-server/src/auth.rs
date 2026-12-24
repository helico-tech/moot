//! Who is asking: a browser by its session cookie, a program by its bearer token.

use axum::http::{HeaderMap, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::{ApiError, ErrorCode, Role};
use sha2::{Digest, Sha256};

use crate::{App, store};

/// How many characters a new password must have.
pub const MIN_PASSWORD: u32 = 10;

/// Who is signed in.
#[derive(Debug, Clone)]
pub struct Caller {
    pub id: i64,
    pub role: Role,
}

/// 32 random bytes from the OS, in 43 characters: what a cookie, a token or a link holds.
pub fn secret() -> Result<String, ApiError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| store::Error::Other(format!("no random bytes: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// All that the database keeps of a secret.
pub fn hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// The user behind a request; `None` when nobody is signed in, or no longer. A request that comes with a cookie must come
/// from moot's own pages, else it is `forbidden`. One with a bearer token may come from anywhere: its cookie is ignored.
pub async fn identify(app: &App, headers: &HeaderMap) -> Result<Option<Caller>, ApiError> {
    if bearer(headers).is_some() {
        return token_caller(app, headers).await;
    }
    let Some(value) = cookie(headers, cookie_name(app, headers)) else { return Ok(None) };
    if !same_origin(headers) {
        return Err(ApiError::new(ErrorCode::Forbidden, "This request came from another site."));
    }
    let (hash, now) = (hash(value), app.clock.now());
    Ok(app.store.read(move |tx| store::session_caller(tx, &hash, now)).await?)
}

/// The user behind a bearer token, and never behind a cookie.
pub async fn token_caller(app: &App, headers: &HeaderMap) -> Result<Option<Caller>, ApiError> {
    let Some(token) = bearer(headers) else { return Ok(None) };
    let hash = hash(token);
    Ok(app.store.read(move |tx| store::token_caller(tx, &hash)).await?)
}

pub fn sign_in_first() -> ApiError {
    ApiError::new(ErrorCode::Unauthorized, "Sign in to go on.")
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

/// The one name that fits this request: a page on plain HTTP can set `moot_session`, but not `__Host-` names.
fn cookie_name(app: &App, headers: &HeaderMap) -> &'static str {
    let ours = app.url.as_deref().and_then(|url| url.strip_prefix("https://"));
    let https = text(headers, "x-forwarded-proto") == Some("https")
        || ours.zip(text(headers, "host")).is_some_and(|(ours, host)| ours.eq_ignore_ascii_case(host));
    if https { "__Host-moot_session" } else { "moot_session" }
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
