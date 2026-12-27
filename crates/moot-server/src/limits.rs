//! How often somebody may ask: token buckets in memory. The table is in contract.md, section 6.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use moot_api::{ApiError, ErrorCode};
use tokio::time::Instant;

use crate::auth;
use crate::auth::{Asks, Caller};
use crate::ops::Cx;

/// A bucket holds `size`, and gets one back each `every`.
#[derive(Debug, Clone, Copy)]
struct Rate {
    size: u32,
    every: Duration,
}

const fn rate(size: u32, every: Duration) -> Rate {
    Rate { size, every }
}

/// What asks for a passkey, for the secret of a link, or for the way to the login provider.
const LINK: Rate = rate(120, Duration::from_secs(1));
/// What one person writes, from all their browsers and tokens.
const MESSAGES: Rate = rate(30, Duration::from_secs(1));
/// What one incoming webhook posts.
const HOOK: Rate = rate(30, Duration::from_secs(1));
const OTHER: Rate = rate(300, Duration::from_millis(50));

/// Whose bucket it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Link(IpAddr),
    /// The workspace, and the user in it.
    Writer(i64, i64),
    /// The workspace, and the webhook in it.
    Hook(i64, i64),
    Session(i64),
    /// The workspace, and the token in it.
    Token(i64, i64),
    Nobody(IpAddr),
}

#[derive(Debug, Default)]
pub struct Limits(Mutex<Buckets>);

impl Limits {
    /// Takes one from the bucket that this call counts in, or says how long to wait.
    pub fn check(&self, cx: &Cx, op: &str) -> Result<(), ApiError> {
        let from = cx.address;
        let Asks { account, caller } = &cx.asks;
        let (key, rate) = match op {
            "setup.start"
            | "setup.finish"
            | "auth.start"
            | "auth.finish"
            | "auth.use_link"
            | "auth.use_provider"
            | "passkey.start"
            | "passkey.finish"
            | "provider.connect"
            | "provider.again"
            | "invite.show"
            | "invite.start"
            | "invite.finish"
            | "invite.use_provider"
            | "invite.join" => (Key::Link(from), LINK),
            "message.send" if let Some(caller) = caller => (Key::Writer(caller.workspace, caller.id), MESSAGES),
            _ => {
                let whose = match (account, caller) {
                    (Some(account), _) => Key::Session(account.session),
                    (None, Some(Caller { workspace, key: auth::Key::Token(id), .. })) => Key::Token(*workspace, *id),
                    _ => Key::Nobody(from),
                };
                (whose, OTHER)
            }
        };
        self.take(key, rate)
    }

    /// The same for what comes in through a webhook.
    pub fn check_hook(&self, workspace: i64, webhook: i64) -> Result<(), ApiError> {
        self.take(Key::Hook(workspace, webhook), HOOK)
    }

    fn take(&self, key: Key, rate: Rate) -> Result<(), ApiError> {
        let mut buckets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.take(key, rate, Instant::now()).map_err(too_many)
    }
}

/// `retry_after` is rounded up, so whoever waits that long gets through. The sentence is rounded up further: nobody counts
/// 47 seconds.
fn too_many(wait: Duration) -> ApiError {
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

/// The buckets that are not full, each with the moment at which it will be. A full one needs no place here.
#[derive(Debug, Default)]
struct Buckets {
    full_at: HashMap<Key, Instant>,
    /// With more than this many, those that are full again go.
    many: usize,
}

impl Buckets {
    /// Or says how long until there is one. A refused try takes nothing.
    fn take(&mut self, key: Key, rate: Rate, now: Instant) -> Result<(), Duration> {
        let full_at = self.full_at.get(&key).map_or(now, |at| now.max(*at)) + rate.every;
        // An empty bucket is full again after `size` times `every`. This one would need longer.
        let wait = (full_at - now).saturating_sub(rate.every * rate.size);
        if !wait.is_zero() {
            return Err(wait);
        }
        self.full_at.insert(key, full_at);
        if self.full_at.len() > self.many {
            self.full_at.retain(|_, at| *at > now);
            // Looking through all of them each time would take longer the more there are.
            self.many = (self.full_at.len() * 2).max(1000);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_bucket_fills_up_again() {
        let (mut buckets, start) = (Buckets::default(), Instant::now());
        let mut take = |at| buckets.take(Key::Writer(1, 2), MESSAGES, at);
        for _ in 0..30 {
            assert_eq!(take(start), Ok(()));
        }
        // A refused try takes nothing: the wait does not grow.
        for _ in 0..100 {
            assert_eq!(take(start), Err(SECOND));
        }
        assert_eq!(take(start + SECOND / 4), Err(SECOND * 3 / 4));
        assert_eq!(take(start + SECOND), Ok(()), "one a second");
        assert_eq!(take(start + SECOND), Err(SECOND));
        // However long she waits, it is never more than 30.
        let later = start + 3600 * SECOND;
        for _ in 0..30 {
            assert_eq!(take(later), Ok(()));
        }
        assert_eq!(take(later), Err(SECOND));
        // Somebody else has another one.
        assert_eq!(buckets.take(Key::Writer(2, 2), MESSAGES, later), Ok(()));
    }

    #[test]
    fn a_full_bucket_is_dropped() {
        let (mut buckets, start) = (Buckets::default(), Instant::now());
        for i in 0..10_000_u32 {
            let from = IpAddr::from(i.to_be_bytes());
            buckets.take(Key::Nobody(from), OTHER, start + SECOND * i).unwrap();
            assert!(buckets.full_at.len() <= 1001);
        }
    }

    #[test]
    fn the_wait_in_words() {
        for (wait, seconds, words) in [
            (Duration::from_millis(1), 1, "1 second"),
            (SECOND, 1, "1 second"),
            (Duration::from_millis(1001), 2, "2 seconds"),
            (41 * SECOND, 41, "50 seconds"),
            (50 * SECOND, 50, "50 seconds"),
            (Duration::from_millis(50_001), 51, "1 minute"),
            (60 * SECOND, 60, "1 minute"),
            (61 * SECOND, 61, "2 minutes"),
        ] {
            let e = too_many(wait);
            let message = format!("Too many tries. Wait {words} and try again.");
            assert_eq!((e.code, e.retry_after, e.message), (ErrorCode::RateLimited, Some(seconds), message));
        }
    }
}
