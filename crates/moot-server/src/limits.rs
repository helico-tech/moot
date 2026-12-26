//! How often somebody may ask: token buckets in memory. The table is in contract.md, section 6.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use moot_api::{ApiError, ErrorCode};
use serde_json::Value;
use tokio::time::Instant;

use crate::auth::{Asks, Caller};
use crate::ops::Cx;
use crate::{auth, text};

/// A bucket holds `size`, and gets one back each `every`.
#[derive(Debug, Clone, Copy)]
struct Rate {
    size: u32,
    every: Duration,
}

const fn rate(size: u32, every: Duration) -> Rate {
    Rate { size, every }
}

/// One person's password, from one address.
const PASSWORD: Rate = rate(10, Duration::from_secs(60));
/// Everyone's, from one address.
const PASSWORDS: Rate = rate(30, Duration::from_secs(20));
/// What asks for a passkey, or for the secret of a link.
const LINK: Rate = rate(120, Duration::from_secs(1));
/// What one person writes, from all their browsers and tokens.
const MESSAGES: Rate = rate(30, Duration::from_secs(1));
const OTHER: Rate = rate(300, Duration::from_millis(50));

/// Whose bucket it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Password(IpAddr, String),
    Passwords(IpAddr),
    Link(IpAddr),
    /// The workspace, and the user in it.
    Writer(i64, i64),
    Session(i64),
    /// The workspace, and the token in it.
    Token(i64, i64),
    Nobody(IpAddr),
}

#[derive(Debug, Default)]
pub struct Limits(Mutex<Buckets>);

impl Limits {
    /// Takes one from each bucket that this call counts in, or says how long to wait.
    pub fn check(&self, cx: &Cx, op: &str, input: &Value) -> Result<(), ApiError> {
        let from = cx.address;
        let Asks { account, caller } = &cx.asks;
        let all = match op {
            "auth.login" => {
                // Empty when nobody can have it.
                let handle = input["handle"].as_str().and_then(|handle| text::handle(handle).ok()).unwrap_or_default();
                vec![(Key::Password(from, handle), PASSWORD), (Key::Passwords(from), PASSWORDS)]
            }
            "setup.complete" | "setup.start" | "setup.finish" | "auth.start" | "auth.finish" | "auth.use_link"
            | "invite.show" | "invite.start" | "invite.finish" | "invite.accept" => vec![(Key::Link(from), LINK)],
            "message.send" if let Some(caller) = caller => vec![(Key::Writer(caller.workspace, caller.id), MESSAGES)],
            _ => {
                let whose = match (account, caller) {
                    (Some(account), _) => Key::Session(account.session),
                    (None, Some(Caller { workspace, key: auth::Key::Token(id), .. })) => Key::Token(*workspace, *id),
                    _ => Key::Nobody(from),
                };
                vec![(whose, OTHER)]
            }
        };
        let mut buckets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.take(all, Instant::now()).map_err(too_many)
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
    /// From all of them, or from none.
    fn take(&mut self, all: Vec<(Key, Rate)>, now: Instant) -> Result<(), Duration> {
        let full_at = |key: &Key, rate: Rate| self.full_at.get(key).map_or(now, |at| now.max(*at)) + rate.every;
        let after: Vec<_> = all.into_iter().map(|(key, rate)| (full_at(&key, rate), key, rate)).collect();
        // An empty bucket is full again after `size` times `every`. This one would need longer.
        let over = after.iter().map(|(at, _, rate)| (*at - now).saturating_sub(rate.every * rate.size)).max();
        if let Some(wait) = over.filter(|wait| !wait.is_zero()) {
            return Err(wait);
        }
        self.full_at.extend(after.into_iter().map(|(at, key, _)| (key, at)));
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
    use std::net::Ipv4Addr;

    use super::*;

    const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const SECOND: Duration = Duration::from_secs(1);

    fn password(handle: &str) -> Vec<(Key, Rate)> {
        vec![(Key::Password(HERE, handle.into()), PASSWORD), (Key::Passwords(HERE), PASSWORDS)]
    }

    #[test]
    fn a_bucket_fills_up_again() {
        let (mut buckets, start) = (Buckets::default(), Instant::now());
        for _ in 0..10 {
            assert_eq!(buckets.take(password("ada"), start), Ok(()));
        }
        assert_eq!(buckets.take(password("ada"), start), Err(60 * SECOND));
        assert_eq!(buckets.take(password("ada"), start + 59 * SECOND), Err(SECOND));
        assert_eq!(buckets.take(password("ada"), start + 60 * SECOND), Ok(()), "one a minute");
        assert_eq!(buckets.take(password("ada"), start + 60 * SECOND), Err(60 * SECOND));
        // However long she waits, it is never more than 10.
        let later = start + 3600 * SECOND;
        for _ in 0..10 {
            assert_eq!(buckets.take(password("ada"), later), Ok(()));
        }
        assert_eq!(buckets.take(password("ada"), later), Err(60 * SECOND));
    }

    #[test]
    fn a_refused_try_takes_nothing() {
        let (mut buckets, start) = (Buckets::default(), Instant::now());
        for _ in 0..100 {
            let _ = buckets.take(password("ada"), start);
        }
        // The address has 20 of its 30 left, for others.
        for i in 0..20 {
            assert_eq!(buckets.take(password(&format!("user-{i}")), start), Ok(()));
        }
        assert_eq!(buckets.take(password("ben"), start), Err(20 * SECOND), "three a minute");
        assert!(!buckets.full_at.contains_key(&Key::Password(HERE, "ben".into())));
    }

    #[test]
    fn a_full_bucket_is_dropped() {
        let (mut buckets, start) = (Buckets::default(), Instant::now());
        for i in 0..10_000_u32 {
            let from = IpAddr::from(i.to_be_bytes());
            buckets.take(vec![(Key::Nobody(from), OTHER)], start + SECOND * i).unwrap();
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
