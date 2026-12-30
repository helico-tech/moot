//! The web app's policy and navigation check, shared with the Worker without Axum.
pub const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; \
    font-src 'self'; connect-src 'self'; media-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; \
    form-action 'self'; frame-ancestors 'none'";

/// On plain HTTP a browser may say only what it would like to get. A picture asks for no HTML.
pub fn is_opened(mode: Option<&str>, accept: Option<&str>) -> bool {
    let has = |header: Option<&str>, what: &str| header.is_some_and(|v| v.is_ascii() && v.contains(what));
    has(mode, "navigate") || has(accept, "text/html")
}
