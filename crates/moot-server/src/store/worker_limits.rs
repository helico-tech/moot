//! Admission commits separately: a later role, input or handler error still counts.
use std::time::Duration;

use moot_api::{Limit, Time};

use super::{Error, Kind, OptionalExtension, Result, Store, Transaction};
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
        self.write(|tx, _| charge(tx, kind, owner, key.limit(), now), |_| {})
    }
}

fn charge(tx: &Transaction, kind: &str, owner: i64, limit: Limit, now: Time) -> Result<()> {
    let full_at: Option<i64> = tx
        .query_row("SELECT full_at FROM rate_buckets WHERE kind = ?1 AND owner = ?2", (kind, owner), |r| r.get(0))
        .optional()?;
    let remaining = full_at.unwrap_or(now.0).saturating_sub(now.0).max(0);
    let full = bucket::take(limit, Duration::from_millis(remaining as u64)).map_err(bucket::too_many)?;
    let next = now.0.checked_add(full.as_millis() as i64).ok_or(Error::Value)?;
    tx.execute(
        "INSERT INTO rate_buckets (kind, owner, full_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(kind, owner) DO UPDATE SET full_at = excluded.full_at",
        (kind, owner, next),
    )?;
    if full_at.is_none() {
        // Reclaim expired keys faster than new ones arrive, with bounded work per insertion.
        tx.execute(
            "DELETE FROM rate_buckets WHERE rowid IN
             (SELECT rowid FROM rate_buckets WHERE full_at <= ?1 ORDER BY full_at LIMIT 8)",
            [now.0],
        )?;
    }
    Ok(())
}
