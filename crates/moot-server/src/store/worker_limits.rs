//! Admission commits separately: a later role, input or handler error still counts.
use std::time::Duration;

use moot_api::{ApiError, Limit, Time};

use super::{Error, Kind, OptionalExtension, Result, Store, Transaction, params};
use crate::bucket::{self, Credential, Key};
use crate::identity::{Asks, Caller};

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
        match wait {
            Some(wait) => Err(bucket::too_many(wait).into()),
            None => Ok(()),
        }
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
        match charge(self, kind, owner, key.limit(), now)? {
            Some(wait) => Err(bucket::too_many(wait).into()),
            None => Ok(()),
        }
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

fn charge(tx: &Transaction, kind: &str, owner: i64, limit: Limit, now: Time) -> Result<Option<Duration>> {
    let saved: Option<(i64, Option<i64>)> = tx
        .query_row("SELECT full_at, charged_at FROM rate_buckets WHERE kind = ?1 AND owner = ?2", (kind, owner), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let (full_at, charged_at) = saved.unwrap_or((now.0, None));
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
    if let Some(wait) = wait {
        if next == full_at && charged_at.is_some() {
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
