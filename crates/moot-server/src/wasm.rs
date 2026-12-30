//! JS isolate. No process uptime, threads or persistent in-memory timer.
use crate::webhooks::{self, CheckedOutgoing, Outgoing};
use moot_api::{ApiError, DID_NOT_WORK, ErrorCode, Time};

#[derive(Clone, Copy, Debug, Default)]
pub struct Clock;

impl Clock {
    /// Wall time during a request. It need not advance between I/O calls.
    pub fn now(&self) -> Time {
        Time(js_sys::Date::now() as i64)
    }
}

pub(crate) fn no_random() -> ApiError {
    ApiError::new(ErrorCode::Internal, DID_NOT_WORK)
}

/// Cloudflare, not a preliminary DNS lookup, controls the connection (ADR 0022).
/// Check the normalized host: the URL parser also recognizes non-decimal IPv4 forms.
fn public_https(url: &url::Url) -> Result<(), ApiError> {
    let invalid = || crate::input::invalid("Use a public HTTPS address without a username or password.").at("url");
    let host = url.domain().ok_or_else(invalid)?;
    let host = host.strip_suffix('.').unwrap_or(host);
    let local = ["localhost", "local", "internal", "lan", "home", "home.arpa"];
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || !host.contains('.')
        || host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || local
            .iter()
            .any(|name| host.strip_suffix(name).is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('.')))
    {
        return Err(invalid());
    }
    Ok(())
}

pub fn check_webhook(hook: Outgoing) -> Result<CheckedOutgoing, ApiError> {
    public_https(hook.url())?;
    Ok(CheckedOutgoing(hook))
}

/// Check stored destinations again, including addresses saved under an older policy.
pub fn webhook_destination(typed: &str) -> Result<String, ApiError> {
    let (url, _) = webhooks::address(typed)?;
    public_https(&url)?;
    Ok(url.into())
}
