//! A request takes one token. Each host keeps the time when the bucket will be full again.
use std::time::Duration;

use moot_api::{ApiError, ErrorCode, Limit};

use crate::identity::{Asks, With};

/// The ordinary authenticated buckets. Only ids from a successful lookup, never supplied keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Session(i64),
    AccountToken(i64),
    /// Workspace and token within it.
    Token(i64, i64),
    WorkspaceMaker(i64),
}

impl Key {
    /// A session counts even when the workspace is missing or the account is not a member.
    pub(crate) fn of(asks: &Asks, limit: Limit) -> Option<Self> {
        if let Some(me) = &asks.account {
            return Some(match &me.with {
                _ if limit == Limit::Workspaces => Self::WorkspaceMaker(me.id),
                With::Session(open) => Self::Session(open.id),
                With::Token(key) => Self::AccountToken(key.id),
            });
        }
        let caller = asks.caller.as_ref()?;
        Some(Self::Token(caller.workspace, caller.token()?))
    }

    pub(crate) fn limit(self) -> Limit {
        match self {
            Self::WorkspaceMaker(_) => Limit::Workspaces,
            _ => Limit::Others,
        }
    }
}

/// Time until full after taking one, or the wait until one is available. Refusal costs nothing.
pub(crate) fn take(limit: Limit, remaining: Duration) -> Result<Duration, Duration> {
    let full = remaining + limit.every();
    let wait = full.saturating_sub(limit.every() * limit.size());
    if wait.is_zero() { Ok(full) } else { Err(wait) }
}

/// `retry_after` is rounded up, so whoever waits that long gets through. The sentence is rounded up further: nobody counts
/// 47 seconds.
pub(crate) fn too_many(wait: Duration) -> ApiError {
    let seconds = u32::try_from(wait.as_secs()).unwrap_or(u32::MAX).saturating_add(u32::from(wait.subsec_nanos() > 0));
    let (count, unit) = match seconds {
        0..=10 => (seconds, "second"),
        11..=50 => (seconds.next_multiple_of(10), "second"),
        _ => (seconds.div_ceil(60), "minute"),
    };
    let s = if count == 1 { "" } else { "s" };
    let message = format!("Too many tries. Wait {count} {unit}{s} and try again.");
    ApiError { retry_after: Some(seconds), ..ApiError::new(ErrorCode::RateLimited, message) }
}
