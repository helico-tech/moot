//! The Server records a completed Workspace call separately from the operation's own transactions.
use std::time::Duration;

use moot_api::{Scope, Time};

use super::{
    Error, Kind, LogRun, OptionalExtension, QueryError, QueryResult, Result, Row, Store, Transaction, lifecycle,
    params, temporary_log,
};
use crate::row;
use crate::timings::{Highs, Minute};

pub struct Timing {
    pub received: Time,
    pub admitted: Time,
    pub finished: Time,
    pub workspace_wait_ms: i64,
}

fn minute(row: &Row) -> QueryResult<Minute> {
    let op = row::find(&row.text(1)?).filter(|op| op.scope == Scope::Workspace).ok_or(QueryError::Value)?;
    let ms = |i| -> QueryResult<Duration> {
        let n = u64::try_from(row.get::<_, i64>(i)?).map_err(|_| QueryError::Value)?;
        Ok(Duration::from_millis(n))
    };
    Ok(Minute { at: row.get(0)?, slowest: Some((op.id, ms(2)?)), wait: ms(3)? })
}

impl LogRun {
    pub fn record_timing(
        &self,
        db: &Store,
        key: &lifecycle::Key,
        op: &row::Row,
        timing: Timing,
        now: Time,
    ) -> Result<()> {
        let Timing { received, admitted, finished, workspace_wait_ms } = timing;
        if db.kind() != Kind::Server
            || op.scope != Scope::Workspace
            || received.0 < 0
            || received > admitted
            || admitted > finished
            || finished < self.started_at
            || finished.0 > 9_007_199_254_740_991
        {
            return Err(Error::Value);
        }
        let elapsed = finished.0 - received.0;
        if !(0..=elapsed).contains(&workspace_wait_ms) {
            return Err(Error::Value);
        }
        let wait = workspace_wait_ms.max(admitted.0 - received.0);
        let at = Minute::at(finished);
        let slot = Minute::slot(at) as i64;
        db.write(
            |tx, _| {
                let sql = "SELECT minute, op, slowest_ms, longest_wait_ms FROM workspace_timings
                           WHERE workspace_id = ?1 AND slot = ?2 AND generation = ?3 AND minute >= ?4";
                let old = tx
                    .query_row(sql, params![key.id, slot, self.generation, at], minute)
                    .optional()?
                    .unwrap_or_default();
                // A reversal must not replace a more recent minute that shares this slot.
                if old.at > at {
                    return Ok(());
                }
                let mut next = old;
                next.add(at, op.id, Duration::from_millis(elapsed as u64), Duration::from_millis(wait as u64));
                if next == old {
                    return Ok(());
                }
                lifecycle::check_current(tx, key, false)?;
                // A file receipt can predate cleanup. Never rewind the override clock to the receipt.
                temporary_log::observe(tx, self.version, self.generation, now)?;
                let (name, took) = next.slowest.ok_or(Error::Value)?;
                let sql = "INSERT OR REPLACE INTO workspace_timings
                           (workspace_id, slot, generation, minute, op, slowest_ms, longest_wait_ms)
                           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";
                tx.execute(
                    sql,
                    params![
                        key.id,
                        slot,
                        self.generation,
                        at,
                        name,
                        took.as_millis() as i64,
                        next.wait.as_millis() as i64
                    ],
                )?;
                Ok(())
            },
            |_| {},
        )
    }

    /// In slot order, just like the native ring, including when two minutes have equal maxima.
    pub fn timings(&self, tx: &Transaction, workspace: i64, now: Time) -> Result<Option<Highs>> {
        if now < self.started_at {
            return Err(Error::Value);
        }
        temporary_log::current(tx, self.version, self.generation)?;
        let at = Minute::at(now);
        let hour = tx
            .prepare_cached(
                "SELECT minute, op, slowest_ms, longest_wait_ms FROM workspace_timings
                 WHERE workspace_id = ?1 AND generation = ?2 AND minute BETWEEN ?3 AND ?4 ORDER BY slot LIMIT 60",
            )?
            .query_map(params![workspace, self.generation, at - 59, at], minute)?
            .collect::<QueryResult<Vec<_>>>()?;
        Ok(Minute::highs(&hour, now))
    }
}
