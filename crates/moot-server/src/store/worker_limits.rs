//! Admission commits separately: a later role, input or handler error still counts.
use std::time::Duration;

use moot_api::{Limit, Time};

use super::{Error, Kind, OptionalExtension, Result, Store, Transaction, params};
use crate::bucket::{self, Key};
use crate::identity::Asks;

impl Store {
    /// Server has the account, Workspace has only the caller. A bearer on the way to a
    /// workspace and a session already counted at Server have no local key.
    pub fn charge(&self, asks: &Asks, limit: Limit, now: Time) -> Result<()> {
        if !matches!(limit, Limit::Others | Limit::Workspaces) {
            return Ok(());
        }
        let Some(key) = Key::of(asks, limit) else { return Ok(()) };
        let (kind, owner) = match (self.kind(), key) {
            (Kind::Server, Key::Session(id)) => ("session", id),
            (Kind::Server, Key::AccountToken(id)) | (Kind::Workspace, Key::Token(_, id)) => ("token", id),
            (Kind::Server, Key::WorkspaceMaker(id)) => ("creator", id),
            _ => return Err(Error::WrongSchema),
        };
        // A refusal can still correct a clock jump. Return the error only after that commits.
        let wait = self.write(|tx, _| charge(tx, kind, owner, key.limit(), now), |_| {})?;
        match wait {
            Some(wait) => Err(bucket::too_many(wait).into()),
            None => Ok(()),
        }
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
    if wait.is_some() && next == full_at && charged_at.is_some() {
        return Ok(wait);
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
