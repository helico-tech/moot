//! Admission commits separately: a later role, input or handler error still counts.
use std::net::IpAddr;
use std::time::Duration;

use moot_api::{ApiError, Limit, Time};

use super::{Error, Kind, OptionalExtension, Result, Store, Transaction, params};
use crate::bucket::{self, Credential, Key};
use crate::identity::{Asks, Caller, SignedIn};

/// A bad key never drains another kind or a public operation's bucket.
#[derive(Clone, Copy)]
pub enum AddressLimit {
    Anonymous,
    WrongToken,
    WrongSession,
    WrongSite,
    WrongWebhook,
}

impl Store {
    /// Admission only. Server counts ordinary sessions; a message or search waits for the
    /// workspace to identify its user. A workspace bearer has no identity on Server.
    pub fn charge(&self, asks: &Asks, limit: Limit, now: Time) -> Result<()> {
        match limit {
            Limit::Links => return Ok(()),
            Limit::Messages | Limit::Searches if self.kind() == Kind::Server => return Ok(()),
            Limit::Messages | Limit::Searches | Limit::Others | Limit::Workspaces => {}
            _ => return Err(Error::Value),
        }
        let Some(key) = Key::of(asks, limit) else { return Ok(()) };
        self.take(key, now)
    }

    /// Server only, after looking up any supplied key. Only the trusted address group counts.
    pub fn charge_address(&self, which: AddressLimit, address: IpAddr, now: Time) -> Result<()> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        let kind = match which {
            AddressLimit::Anonymous => "anonymous",
            AddressLimit::WrongToken => "token",
            AddressLimit::WrongSession => "session",
            AddressLimit::WrongSite => "site",
            AddressLimit::WrongWebhook => "webhook",
        };
        let digest = crate::secrets::hash(&address.to_string());
        let wait = self.write(|tx, _| charge_address(tx, kind, &digest, now), |_| {})?;
        admitted(wait)
    }

    /// In client.report, after validating all fields and just before recording an accepted report.
    pub fn charge_report(&self, me: &SignedIn, now: Time) -> Result<()> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        me.session()?;
        let wait = self.write(|tx, _| report(tx, me.id, now), |_| {})?;
        admitted(wait)
    }

    /// The verified uploader of the bytes. For inline content, after admission but before
    /// decoding. Issuing an upload address alone does not count.
    pub fn charge_upload(&self, caller: &Caller, now: Time) -> Result<()> {
        self.take(Key::upload(caller), now)
    }

    /// After authenticating an incoming webhook in this workspace, before parsing its post.
    /// Both ids must come from the trusted lookup, never from the request.
    pub fn charge_hook(&self, workspace: i64, webhook: i64, now: Time) -> Result<()> {
        self.take(Key::Hook(workspace, webhook), now)
    }

    /// After any required confirmation, never for a browser adding a channel member.
    /// Charge sessions and server tokens on Server, workspace tokens on their own Workspace.
    pub fn charge_destroys(&self, asks: &Asks, now: Time) -> Result<()> {
        let key = Key::of(asks, Limit::Destroys).ok_or(Error::Value)?;
        self.take(key, now)
    }

    fn take(&self, key: Key, now: Time) -> Result<()> {
        let (database, kind, owner) = slot(key);
        if self.kind() != database {
            return Err(Error::WrongSchema);
        }
        // A refusal can still correct a clock jump. Return the error only after that commits.
        let wait = self.write(|tx, _| charge(tx, kind, owner, key.limit(), now), |_| {})?;
        admitted(wait)
    }
}

fn admitted(wait: Option<Duration>) -> Result<()> {
    match wait {
        Some(wait) => Err(bucket::too_many(wait).into()),
        None => Ok(()),
    }
}

impl Transaction<'_> {
    /// Inside the workspace write, after checking names and existing DMs and immediately
    /// before inserting a new channel, bot or DM. Propagate refusal to Store::write.
    pub fn charge_makes(&self, caller: &Caller, now: Time) -> Result<()> {
        if self.writable != Some(Kind::Workspace) {
            return Err(Error::WrongSchema);
        }
        let key = Key::Maker(caller.workspace, caller.id);
        let (_, kind, owner) = slot(key);
        admitted(charge(self, kind, owner, key.limit(), now)?)
    }
}

/// The verified workspace selects the Durable Object. Only the local id is stored there.
fn slot(key: Key) -> (Kind, &'static str, i64) {
    match key {
        Key::Ordinary(Credential::Session(id)) => (Kind::Server, "session", id),
        Key::Ordinary(Credential::AccountToken(id)) => (Kind::Server, "token", id),
        Key::Ordinary(Credential::Token(_, id)) => (Kind::Workspace, "token", id),
        Key::WorkspaceMaker(id) => (Kind::Server, "creator", id),
        Key::Destroys(Credential::Session(id)) => (Kind::Server, "session_destroys", id),
        Key::Destroys(Credential::AccountToken(id)) => (Kind::Server, "token_destroys", id),
        Key::Destroys(Credential::Token(_, id)) => (Kind::Workspace, "token_destroys", id),
        Key::Writer(_, id) => (Kind::Workspace, "messages", id),
        Key::Searcher(_, id) => (Kind::Workspace, "searches", id),
        Key::Uploader(_, id) => (Kind::Workspace, "uploads", id),
        Key::Maker(_, id) => (Kind::Workspace, "makes", id),
        Key::Hook(_, id) => (Kind::Workspace, "webhook", id),
    }
}

/// Unlike admission, a maker's refusal must roll back the surrounding application write.
/// Match the original row so changes from a rolled-back transaction cannot be copied back.
#[derive(Debug)]
pub struct MakerCorrection {
    owner: i64,
    full_at: i64,
    charged_at: Option<i64>,
    next: i64,
    now: Time,
    wait: Duration,
}

impl MakerCorrection {
    pub(super) fn correct(self, tx: &Transaction) -> Result<ApiError> {
        tx.execute(
            "UPDATE rate_buckets SET full_at = ?1, charged_at = ?2
             WHERE kind = 'makes' AND owner = ?3 AND full_at = ?4 AND charged_at IS ?5",
            params![self.next, self.now.0, self.owner, self.full_at, self.charged_at],
        )?;
        Ok(bucket::too_many(self.wait))
    }
}

fn deadline(limit: Limit, full_at: i64, charged_at: Option<i64>, now: Time) -> Result<(i64, Option<Duration>)> {
    // Going back cannot add debt. For older rows without a timestamp keep the outstanding
    // deadline, but at worst start with an empty bucket, never a wait longer than one refill.
    let since = now.0.max(charged_at.unwrap_or(now.0));
    let remaining =
        Duration::from_millis(full_at.saturating_sub(since).max(0) as u64).min(limit.every() * limit.size());
    let (debt, wait) = match bucket::take(limit, remaining) {
        Ok(full) => (full, None),
        Err(wait) => (remaining, Some(wait)),
    };
    let next = now.0.checked_add(debt.as_millis() as i64).ok_or(Error::Value)?;
    Ok((next, wait))
}

fn charge_address(tx: &Transaction, kind: &str, digest: &[u8; 32], now: Time) -> Result<Option<Duration>> {
    let saved: Option<(i64, i64)> = tx
        .query_row(
            "SELECT full_at, charged_at FROM address_buckets WHERE kind = ?1 AND address = ?2",
            (kind, digest),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (full_at, charged_at) = saved.unwrap_or((now.0, now.0));
    let (next, wait) = deadline(Limit::Others, full_at, Some(charged_at), now)?;
    if wait.is_some() && next == full_at && charged_at == now.0 {
        return Ok(wait);
    }
    tx.execute(
        "INSERT INTO address_buckets (kind, address, full_at, charged_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(kind, address) DO UPDATE SET full_at = excluded.full_at, charged_at = excluded.charged_at",
        params![kind, digest, next, now.0],
    )?;
    if saved.is_none() {
        tx.execute(
            "DELETE FROM address_buckets WHERE rowid IN
             (SELECT rowid FROM address_buckets WHERE full_at <= ?1 ORDER BY full_at LIMIT 8)",
            [now.0],
        )?;
    }
    Ok(wait)
}

fn report(tx: &Transaction, account: i64, wall: Time) -> Result<Option<Duration>> {
    // Advance by elapsed milliseconds only. Commit the new baseline even on refusal.
    let now: i64 = tx.query_row(
        "INSERT INTO report_clock VALUES (1, ?1, 0) ON CONFLICT(singleton) DO UPDATE
         SET elapsed = elapsed + max(0, excluded.seen - seen), seen = excluded.seen RETURNING elapsed",
        [wall.0],
        |r| r.get(0),
    )?;
    let wait = |end: i64| Some(Duration::from_millis((end - now) as u64));
    let saved: Option<Vec<i64>> =
        tx.query_row("SELECT ends FROM report_windows WHERE account = ?1", [account], |r| r.json(0)).optional()?;
    if saved.is_none()
        && tx.query_row("SELECT count(*) FROM report_windows", [], |r| r.get::<_, usize>(0))? >= bucket::REPORT_ACCOUNTS
    {
        let (first, end): (i64, i64) =
            tx.query_row("SELECT account, last_end FROM report_windows ORDER BY last_end LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if end > now {
            return Ok(wait(end));
        }
        tx.execute("DELETE FROM report_windows WHERE account = ?1", [first])?;
    }
    let mut ends = saved.unwrap_or_default();
    let last = match bucket::report(&mut ends, now) {
        Ok(last) => last,
        Err(first) => return Ok(wait(first)),
    };
    tx.execute(
        "INSERT INTO report_windows (account, ends, last_end) VALUES (?1, ?2, ?3)
         ON CONFLICT(account) DO UPDATE SET ends = excluded.ends, last_end = excluded.last_end",
        (account, serde_json::to_string(&ends)?, last),
    )?;
    Ok(None)
}

fn charge(tx: &Transaction, kind: &str, owner: i64, limit: Limit, now: Time) -> Result<Option<Duration>> {
    let saved: Option<(i64, Option<i64>)> = tx
        .query_row("SELECT full_at, charged_at FROM rate_buckets WHERE kind = ?1 AND owner = ?2", (kind, owner), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let (full_at, charged_at) = saved.unwrap_or((now.0, None));
    let (next, wait) = deadline(limit, full_at, charged_at, now)?;
    if let Some(wait) = wait {
        if next == full_at && charged_at == Some(now.0) {
            return Ok(Some(wait));
        }
        if limit == Limit::Makes {
            return Err(Error::RebaseMaker(MakerCorrection { owner, full_at, charged_at, next, now, wait }));
        }
    }
    tx.execute(
        "INSERT INTO rate_buckets (kind, owner, full_at, charged_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(kind, owner) DO UPDATE SET full_at = excluded.full_at, charged_at = excluded.charged_at",
        params![kind, owner, next, now.0],
    )?;
    if saved.is_none() {
        // Reclaim expired keys faster than new ones arrive, with bounded work per insertion.
        tx.execute(
            "DELETE FROM rate_buckets WHERE rowid IN
             (SELECT rowid FROM rate_buckets WHERE full_at <= ?1 ORDER BY full_at LIMIT 8)",
            [now.0],
        )?;
    }
    Ok(wait)
}

#[cfg(feature = "worker-checks")]
impl Store {
    /// Both token rows were empty at 100 ms. One predates charged_at.
    pub fn upgraded_limits(&self) -> Result<()> {
        for id in [1, 2] {
            let key = Key::Ordinary(match self.kind() {
                Kind::Server => Credential::AccountToken(id),
                Kind::Workspace => Credential::Token(1, id),
            });
            let refused = |at| {
                matches!(self.take(key, Time(at)), Err(Error::Api(e))
                if e.code == moot_api::ErrorCode::RateLimited && e.retry_after == Some(1))
            };
            if !refused(149) || self.take(key, Time(150)).is_err() || !refused(150) {
                return Err(Error::Value);
            }
        }
        Ok(())
    }
}
