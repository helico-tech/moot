//! How often somebody may ask: token buckets in memory. How many, and for whom: `moot_api::Limit`.

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use moot_api::{ApiError, ErrorCode, Limit};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, timeout};

use crate::auth::{self, Address, Asks, Caller, SignedIn};
use crate::log::{Who, event};
use crate::ops::Cx;

/// Whose bucket it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Link(IpAddr),
    /// The workspace, and the user in it.
    Writer(i64, i64),
    /// The same.
    Uploader(i64, i64),
    /// The same.
    Searcher(i64, i64),
    /// The workspace, and the webhook in it.
    Hook(i64, i64),
    Session(i64),
    /// The workspace, and the token in it.
    Token(i64, i64),
    /// One of the server.
    AccountToken(i64),
    /// What this session destroys.
    SessionDestroys(i64),
    /// The same for a token.
    TokenDestroys(i64, i64),
    /// The same for one of the server.
    AccountTokenDestroys(i64),
    /// The workspace, and the user in it who makes something.
    Maker(i64, i64),
    /// The account that makes a workspace.
    WorkspaceMaker(i64),
    Nobody(IpAddr),
    /// Keys from there that do not work, of one kind. Not `Nobody`: whoever has no key yet needs that to sign in. And one for each kind:
    /// a browser whose session has ended needs its 401 to get to the page for signing in, whatever a script with an old token does.
    Wrong(IpAddr, &'static str),
}

#[derive(Debug, Default)]
pub struct Limits(Mutex<Buckets>, Mutex<Guessed>, Mutex<Reports>);

/// A creation takes a place before inserting anything. Keep it only if the write can commit.
#[derive(Debug)]
pub(crate) struct Maker(Arc<Limits>, Key);

impl Maker {
    /// The workspace writer still holds its turn, so nobody else can have taken from this bucket.
    pub(crate) fn refund(self) {
        let Self(limits, key) = self;
        let mut buckets = limits.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(full) = buckets.full_at.get_mut(&key) {
            *full -= Limit::Makes.every();
        }
    }
}

/// How many wrong keys from one address in ten minutes are a line in the log.
const GUESSED: u32 = 20;
const TEN_MINUTES: Duration = Duration::from_secs(600);

/// The wrong keys of each address, since the first one of the last ten minutes.
#[derive(Debug, Default)]
struct Guessed {
    from: HashMap<IpAddr, (Instant, u32)>,
    /// With more than this many, the old ones go.
    many: usize,
}

impl Guessed {
    fn add(&mut self, from: IpAddr, now: Instant) -> u32 {
        let is_old = |since: Instant| now - since >= TEN_MINUTES;
        if self.from.len() > self.many {
            self.from.retain(|_, (since, _)| !is_old(*since));
            self.many = (self.from.len() * 2).max(1000);
        }
        let (since, tries) = self.from.entry(from).or_insert((now, 0));
        if is_old(*since) {
            (*since, *tries) = (now, 0);
        }
        *tries = tries.saturating_add(1);
        *tries
    }
}

impl Limits {
    /// Takes one from this bucket of whoever calls, or says how long to wait.
    pub fn check(&self, cx: &Cx, limit: Limit) -> Result<(), ApiError> {
        let from = cx.address.ip;
        let Asks { account, caller } = &cx.asks;
        let own = match (limit, account, caller) {
            (Limit::Links, ..) => Some(Key::Link(from)),
            (Limit::Workspaces, Some(me), _) => Some(Key::WorkspaceMaker(me.id)),
            (Limit::Messages, _, Some(caller)) => Some(Key::Writer(caller.workspace, caller.id)),
            (Limit::Searches, _, Some(caller)) => Some(Key::Searcher(caller.workspace, caller.id)),
            (Limit::Uploads, _, Some(caller)) => Some(Key::Uploader(caller.workspace, caller.id)),
            _ => None,
        };
        if let Some(key) = own {
            return self.take(key, limit, who(cx), cx.address);
        }
        // Also for who is not in the workspace: they hear that next.
        let whose = match (account, caller) {
            (Some(me), _) => key_of(me, Key::Session, Key::AccountToken),
            (None, Some(Caller { workspace, key: auth::Key::Token(id), .. })) => Key::Token(*workspace, *id),
            _ => Key::Nobody(from),
        };
        self.take(whose, Limit::Others, who(cx), cx.address)
    }

    /// A strict rolling hour, not a bucket that starts refilling at once. Only accepted reports take a place.
    pub fn check_report(&self, account: i64, clock: &crate::Clock) -> Result<(), ApiError> {
        let mut reports = self.2.lock().unwrap_or_else(PoisonError::into_inner);
        let now = clock.ran();
        if let Err(until) = reports.take(account, now) {
            drop(reports);
            event::http::limited { limit: "reports", who: Who::Account(account), behind_proxy: None }.log();
            return Err(too_many(Duration::from_millis((until - now) as u64)));
        }
        Ok(())
    }

    /// Takes one for a key that does not work, or a request from another site. `kind`: which of these.
    pub fn check_wrong(&self, kind: &'static str, from: Address) -> Result<(), ApiError> {
        self.take(Key::Wrong(from.ip, kind), Limit::Others, Who::Ip(from.ip), from)
    }

    /// One more key from there that does not work. Gives how many there were, when that looks like somebody who tries.
    pub fn guessed(&self, from: IpAddr) -> Option<u32> {
        let tries = self.1.lock().unwrap_or_else(PoisonError::into_inner).add(from, Instant::now());
        (tries >= GUESSED).then_some(tries)
    }

    /// The same for what comes in through a webhook.
    pub fn check_hook(&self, workspace: i64, webhook: i64, from: Address) -> Result<(), ApiError> {
        self.take(Key::Hook(workspace, webhook), Limit::Hook, Who::Webhook(webhook), from)
    }

    /// Takes one for something that is about to be destroyed. For each key, and not for each person: else a thief who keeps it empty would
    /// keep the owner from revoking the stolen token.
    pub fn check_destroys(&self, cx: &Cx) -> Result<(), ApiError> {
        let key = match (&cx.asks.account, &cx.asks.caller) {
            (Some(me), _) => key_of(me, Key::SessionDestroys, Key::AccountTokenDestroys),
            (None, Some(Caller { workspace, key: auth::Key::Token(id), .. })) => Key::TokenDestroys(*workspace, *id),
            _ => Key::Nobody(cx.address.ip),
        };
        self.take(key, Limit::Destroys, who(cx), cx.address)
    }

    /// Takes one for a channel, a bot or a direct message that is about to be made.
    pub(crate) fn check_makes(self: &Arc<Self>, workspace: i64, user: i64) -> Result<Maker, ApiError> {
        let key = Key::Maker(workspace, user);
        self.take(key.clone(), Limit::Makes, Who::User(user), Address::here())?;
        Ok(Maker(self.clone(), key))
    }

    /// `who`: whom the log names. Where the address counts, it is that and nobody.
    fn take(&self, key: Key, limit: Limit, who: Who, from: Address) -> Result<(), ApiError> {
        let who = if let Key::Link(ip) | Key::Nobody(ip) | Key::Wrong(ip, _) = key { Who::Ip(ip) } else { who };
        let taken = self.0.lock().unwrap_or_else(PoisonError::into_inner).take(key, limit, Instant::now());
        taken.map_err(|wait| {
            let of_a_proxy = matches!(who, Who::Ip(_)) && from.of_a_proxy;
            event::http::limited { limit: limit.word(), who, behind_proxy: of_a_proxy.then_some("not_said") }.log();
            too_many(wait)
        })
    }
}

/// One of them, for the log: the token when there is one, else the person.
pub fn who(cx: &Cx) -> Who {
    match (&cx.asks.account, &cx.asks.caller) {
        (_, Some(caller)) => caller.token().map_or(Who::User(caller.id), Who::Token),
        (Some(me), None) => me.token().map_or(Who::Account(me.id), |key| Who::Token(key.id)),
        (None, None) => Who::Ip(cx.address.ip),
    }
}

/// The bucket of somebody with an account, by what they came with.
fn key_of(me: &SignedIn, session: fn(i64) -> Key, token: fn(i64) -> Key) -> Key {
    match &me.with {
        auth::With::Session(open) => session(open.id),
        auth::With::Token(key) => token(key.id),
    }
}

/// How many files one person uploads at once. An upload takes as long as its sender likes, and holds two of the files that the
/// server may have open: a service of macOS has 256 of them.
pub const UPLOADS: usize = 10;
/// How many one person downloads at once. More than a browser asks for by itself: that is 6, or as many as there are pictures on
/// the screen when a proxy speaks HTTP/2 with it.
pub const DOWNLOADS: usize = 20;

/// Who has how many files on their way right now, by their id in the workspace.
#[derive(Debug, Default)]
pub struct AtOnce(Mutex<HashMap<i64, Arc<Semaphore>>>);

impl AtOnce {
    fn of(&self, user: i64, most: usize) -> Arc<Semaphore> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.entry(user).or_insert_with(|| Arc::new(Semaphore::new(most))).clone()
    }

    /// A place for one more, until what it returns is dropped.
    pub fn enter(&self, user: i64, most: usize) -> Result<OwnedSemaphorePermit, ApiError> {
        self.of(user, most).try_acquire_owned().map_err(|_| too_many_at_once(user, most))
    }

    /// The same for who can wait a moment: a page with many pictures asks for all of them, and does not ask again.
    pub async fn wait(&self, user: i64, most: usize, longest: Duration) -> Result<OwnedSemaphorePermit, ApiError> {
        let place = timeout(longest, self.of(user, most).acquire_owned()).await;
        place.ok().and_then(Result::ok).ok_or_else(|| too_many_at_once(user, most))
    }
}

fn too_many_at_once(user: i64, most: usize) -> ApiError {
    let limit = if most == UPLOADS { "uploads_at_once" } else { "downloads_at_once" };
    event::http::limited { limit, who: Who::User(user), behind_proxy: None }.log();
    let message = format!("You have {most} files on their way already. Wait until one is there and try again.");
    ApiError { retry_after: Some(10), ..ApiError::new(ErrorCode::RateLimited, message) }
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

/// At most 1,000 accounts, each with at most 20 reports from the last hour.
#[derive(Debug, Default)]
struct Reports {
    ends: HashMap<i64, Vec<i64>>,
    /// When the last report of each account expires. No scan when there is no room.
    expires: BTreeSet<(i64, i64)>,
}

impl Reports {
    /// Or says when there is room again, without evicting an active account.
    fn take(&mut self, account: i64, now: i64) -> Result<(), i64> {
        if self.ends.len() >= 1000
            && !self.ends.contains_key(&account)
            && let Some(&(end, first)) = self.expires.first()
        {
            if end > now {
                return Err(end);
            }
            self.expires.pop_first();
            self.ends.remove(&first);
        }
        let ends = self.ends.entry(account).or_default();
        if let Some(&last) = ends.last() {
            if ends.len() >= 20 && ends[0] > now {
                return Err(ends[0]);
            }
            self.expires.remove(&(last, account));
            ends.retain(|&end| end > now);
        }
        let end = now + 3_600_000;
        ends.push(end);
        self.expires.insert((end, account));
        Ok(())
    }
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
    fn take(&mut self, key: Key, limit: Limit, now: Instant) -> Result<(), Duration> {
        let full_at = self.full_at.get(&key).map_or(now, |at| now.max(*at)) + limit.every();
        // An empty bucket is full again after `size` times `every`. This one would need longer.
        let wait = (full_at - now).saturating_sub(limit.every() * limit.size());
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
        let mut take = |at| buckets.take(Key::Writer(1, 2), Limit::Messages, at);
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
        assert_eq!(buckets.take(Key::Writer(2, 2), Limit::Messages, later), Ok(()));
    }

    #[test]
    fn many_wrong_keys_from_one_address() {
        let (mut guessed, start) = (Guessed::default(), Instant::now());
        let (one, other) = (IpAddr::from([10, 0, 0, 1]), IpAddr::from([10, 0, 0, 2]));
        assert_eq!((1..=30).map(|_| guessed.add(one, start)).last(), Some(30));
        assert_eq!(guessed.add(other, start), 1);
        assert_eq!(guessed.add(one, start + TEN_MINUTES - SECOND), 31);
        assert_eq!(guessed.add(one, start + TEN_MINUTES), 1);
        for n in 0..10_000_u32 {
            guessed.add(n.to_be_bytes().into(), start + SECOND * n);
            assert!(guessed.from.len() <= 1600);
        }
    }

    #[test]
    fn a_full_report_limit_keeps_active_accounts() {
        let limits = Limits::default();
        let clock = crate::Clock::stopped_at(moot_api::Time(0));
        for account in 0..1000 {
            limits.check_report(account, &clock).unwrap();
        }
        clock.advance(SECOND);
        for _ in 1..20 {
            limits.check_report(0, &clock).unwrap();
        }
        for account in 1000..1100 {
            let error = limits.check_report(account, &clock).unwrap_err();
            assert_eq!((error.code, error.retry_after), (ErrorCode::RateLimited, Some(3599)));
        }
        assert_eq!(limits.check_report(0, &clock).unwrap_err().retry_after, Some(3599));
        clock.advance(SECOND * 3599);
        limits.check_report(1000, &clock).unwrap();
        limits.check_report(0, &clock).unwrap();
        assert_eq!(limits.check_report(0, &clock).unwrap_err().retry_after, Some(1));
        let reports = limits.2.lock().unwrap();
        assert_eq!((reports.ends.len(), reports.expires.len()), (1000, 1000));
    }

    #[test]
    fn a_full_bucket_is_dropped() {
        let (mut buckets, start) = (Buckets::default(), Instant::now());
        for i in 0..10_000_u32 {
            let from = IpAddr::from(i.to_be_bytes());
            buckets.take(Key::Nobody(from), Limit::Others, start + SECOND * i).unwrap();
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
