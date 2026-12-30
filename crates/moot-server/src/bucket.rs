//! A request takes one token. Each host keeps the time when the bucket will be full again.
use std::time::Duration;

use moot_api::{ApiError, ErrorCode, Limit};

use crate::identity::{Asks, Caller, With};

/// Only ids from a successful lookup, never supplied keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Credential {
    Session(i64),
    AccountToken(i64),
    /// Workspace and token within it.
    Token(i64, i64),
}

/// A user's buckets span all their sessions and tokens, but only within one workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Ordinary(Credential),
    Destroys(Credential),
    WorkspaceMaker(i64),
    Writer(i64, i64),
    Searcher(i64, i64),
    Uploader(i64, i64),
    Maker(i64, i64),
    Hook(i64, i64),
}

impl Key {
    /// A session counts even when the workspace is missing or the account is not a member.
    pub(crate) fn of(asks: &Asks, limit: Limit) -> Option<Self> {
        match (limit, &asks.account, &asks.caller) {
            (Limit::Workspaces, Some(me), _) => return Some(Self::WorkspaceMaker(me.id)),
            (Limit::Messages, _, Some(caller)) => return Some(Self::Writer(caller.workspace, caller.id)),
            (Limit::Searches, _, Some(caller)) => return Some(Self::Searcher(caller.workspace, caller.id)),
            (Limit::Uploads, _, Some(caller)) => return Some(Self::upload(caller)),
            _ => {}
        }
        let key = if let Some(me) = &asks.account {
            match &me.with {
                With::Session(open) => Credential::Session(open.id),
                With::Token(key) => Credential::AccountToken(key.id),
            }
        } else {
            let caller = asks.caller.as_ref()?;
            Credential::Token(caller.workspace, caller.token()?)
        };
        Some(if limit == Limit::Destroys { Self::Destroys(key) } else { Self::Ordinary(key) })
    }

    pub(crate) fn upload(caller: &Caller) -> Self {
        Self::Uploader(caller.workspace, caller.id)
    }

    pub(crate) fn limit(self) -> Limit {
        match self {
            Self::Ordinary(_) => Limit::Others,
            Self::Destroys(_) => Limit::Destroys,
            Self::WorkspaceMaker(_) => Limit::Workspaces,
            Self::Writer(..) => Limit::Messages,
            Self::Searcher(..) => Limit::Searches,
            Self::Uploader(..) => Limit::Uploads,
            Self::Maker(..) => Limit::Makes,
            Self::Hook(..) => Limit::Hook,
        }
    }
}

/// Time until full after taking one, or the wait until one is available. Refusal costs nothing.
pub(crate) fn take(limit: Limit, remaining: Duration) -> Result<Duration, Duration> {
    let full = remaining + limit.every();
    let wait = full.saturating_sub(limit.every() * limit.size());
    if wait.is_zero() { Ok(full) } else { Err(wait) }
}

pub(crate) const REPORT_ACCOUNTS: usize = 1000;

/// Reports expire individually, one hour after acceptance. Return the new last expiry,
/// or the first to expire when there is no room. A refusal never changes the window.
pub(crate) fn report(ends: &mut Vec<i64>, now: i64) -> Result<i64, i64> {
    if ends.len() >= 20 && ends[0] > now {
        return Err(ends[0]);
    }
    ends.retain(|&end| end > now);
    let last = now + 3_600_000;
    ends.push(last);
    Ok(last)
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
