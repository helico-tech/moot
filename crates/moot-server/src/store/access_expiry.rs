//! Server only. No dashboard key, challenge or approval belongs in these batches.
use super::{QueryResult, Result, Transaction, access_keys, accounts::SESSION, tokens::UNUSED};
use moot_api::Time;
use std::collections::HashSet;

const BATCH: i64 = 64;

/// For retiring pending steps in this isolate, never for transport or durable storage.
pub struct Ended {
    pub sessions: HashSet<i64>,
    pub tokens: HashSet<(i64, i64)>,
}

impl Ended {
    /// A lost receipt follows one atomic transaction. Before yielding, one missing row
    /// from RETURNING proves the whole deletion committed. Expiry alone proves nothing.
    pub fn confirmed(&self, tx: &Transaction) -> Result<bool> {
        if let Some(&id) = self.sessions.iter().next() {
            return Ok(!super::session_exists(tx, id)?);
        }
        if let Some(&(account, id)) = self.tokens.iter().next() {
            return Ok(!super::account_token_exists(tx, account, id)?);
        }
        Ok(false)
    }
}

pub fn remove(tx: &Transaction, out: &mut super::Out, now: Time) -> Result<Ended> {
    tx.execute(
        "DELETE FROM old_handles WHERE handle IN
         (SELECT handle FROM old_handles WHERE until <= ?1 ORDER BY until LIMIT ?2)",
        [now.0, BATCH],
    )?;
    let sessions = tx
        .prepare_cached(
            "DELETE FROM sessions WHERE id IN
             (SELECT id FROM sessions WHERE last_used_at <= ?1 ORDER BY last_used_at LIMIT ?2) RETURNING id, account_id",
        )?
        .query_map([now.0 - SESSION, BATCH], |r| { out.check.push(r.get(1)?); r.get(0) })?
        .collect::<QueryResult<_>>()?;
    let tokens = tx
        .prepare_cached(
            "DELETE FROM tokens WHERE id IN
             (SELECT id FROM tokens WHERE coalesce(last_used_at, created_at) <= ?1
              ORDER BY coalesce(last_used_at, created_at) LIMIT ?2) RETURNING account_id, id",
        )?
        .query_map([now.0 - UNUSED, BATCH], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<QueryResult<_>>()?;
    // Setup links have no expiry.
    tx.execute(
        "DELETE FROM links WHERE id IN
         (SELECT id FROM links WHERE expires_at <= ?1 ORDER BY expires_at LIMIT ?2)",
        [now.0, BATCH],
    )?;
    let removed = access_keys::remove_full(tx, now, BATCH)?;
    // Share the per-turn budget between full buckets and clock corrections. No charge on wake.
    tx.execute(
        "UPDATE link_limits SET full_at = ?1 + min(?3, max(0, full_at - charged_at)), charged_at = ?1
         WHERE rowid IN (SELECT rowid FROM link_limits WHERE charged_at > ?1 ORDER BY charged_at LIMIT ?2)",
        [now.0, BATCH - removed, access_keys::capacity()],
    )?;
    Ok(Ended { sessions, tokens })
}

/// Each subquery seeks one index edge. Delay only an overdue batch, not a nearer future expiry.
pub fn next(tx: &Transaction, now: Time) -> Result<Option<Time>> {
    let sql = "SELECT (SELECT min(until) FROM old_handles), (SELECT min(last_used_at) FROM sessions),
        (SELECT min(coalesce(last_used_at, created_at)) FROM tokens),
        (SELECT min(expires_at) FROM links WHERE expires_at IS NOT NULL),
        (SELECT min(full_at) FROM link_limits), (SELECT max(charged_at) FROM link_limits)";
    Ok(tx.query_row(sql, [], |r| {
        let at = |i| r.get::<_, Option<i64>>(i);
        let deadlines = [
            at(0)?,
            at(1)?.map(|t| t + SESSION),
            at(2)?.map(|t| t + UNUSED),
            at(3)?,
            at(4)?,
            at(5)?.is_some_and(|t| t > now.0).then_some(now.0),
        ];
        Ok(deadlines.into_iter().flatten().map(|t| Time(if t <= now.0 { now.0 + 1000 } else { t })).min())
    })?)
}
