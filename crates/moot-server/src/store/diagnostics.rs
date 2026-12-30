//! The Server keeps bounded problem history independently of the level. Log lines leave only after commit.
use moot_api::{Number, Problem, Time};

use super::{Error, Kind, OptionalExtension, QueryResult, Result, Row, Store, Transaction, params};
use crate::log::{self, APP, Report, Saved};
use crate::secrets;

const MINUTE: i64 = 60_000;
const MAX: i64 = (1 << 53) - 1;
const BATCH: i64 = 32;

impl Store {
    /// A separate transaction after admission. The host drops a failed observation, never retries the caller.
    pub fn record_report(&self, mut report: Report, number: Number, now: Time) -> Result<Report> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        let digest = secrets::hash(&report.key);
        let fields = serde_json::to_string(&report.saved)?;
        let send = self.write(
            |tx, _| {
                note(tx, &digest, &fields, number, now)?;
                if report.line.is_none() {
                    return Ok(false);
                }
                hold(tx, &digest, &fields, now)
            },
            |_| {},
        )?;
        if !send {
            report.line = None;
        }
        Ok(report)
    }

    /// Drain a bounded batch before any remote repair. The returned deadline competes with the other Server work.
    pub fn due_reports(&self, now: Time, assets: &[&'static str]) -> Result<(Vec<String>, Option<Time>)> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(|tx, _| due(tx, now, assets), |_| {})
    }
}

/// The cursor is a new sequence on every occurrence, even at the same or a lower wall time.
fn note(tx: &Transaction, digest: &[u8; 32], fields: &str, number: Number, now: Time) -> Result<()> {
    let (first, last, count, mut requests): (i64, i64, i64, Vec<Number>) = tx
        .query_row(
            "SELECT first_at, last_at, occurrences, requests FROM diagnostic_problems WHERE event = ?1 AND digest = ?2",
            (APP.event, digest),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.json(3)?)),
        )
        .optional()?
        .unwrap_or((now.0, now.0, 0, Vec::new()));
    requests.push(number);
    requests.drain(..requests.len().saturating_sub(log::NUMBERS));
    tx.execute(
        "INSERT OR REPLACE INTO diagnostic_problems(event, digest, first_at, last_at, occurrences, fields, requests)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            APP.event,
            digest,
            first,
            last.max(now.0),
            (count + 1).min(MAX),
            fields,
            serde_json::to_string(&requests)?
        ],
    )?;
    if count == 0 {
        tx.execute(
            "DELETE FROM diagnostic_problems WHERE seq = (SELECT seq FROM diagnostic_problems
             WHERE event = ?1 ORDER BY seq DESC LIMIT 1 OFFSET ?2)",
            (APP.event, log::PROBLEMS as i64),
        )?;
    }
    Ok(())
}

pub fn problems(tx: &Transaction) -> Result<Vec<(i64, Problem)>> {
    let mut statement = tx.prepare_cached(
        "SELECT seq, first_at, last_at, occurrences, fields, requests FROM diagnostic_problems
         WHERE event = ?1 ORDER BY seq DESC LIMIT ?2",
    )?;
    let rows = statement.query_map((APP.event, log::PROBLEMS as i64), |r| {
        let fields: Saved = r.json(4)?;
        let requests: Vec<Number> = r.json(5)?;
        if requests.len() > log::NUMBERS {
            return Err(super::QueryError::Value);
        }
        Ok((
            r.get(0)?,
            Problem {
                event: APP.event.into(),
                level: APP.level.word().into(),
                first_at: Time(r.get(1)?),
                last_at: Time(r.get(2)?),
                count: r.get::<_, i64>(3)? as u64,
                line: fields.problem().ok_or(super::QueryError::Value)?,
                requests,
            },
        ))
    })?;
    Ok(rows.collect::<QueryResult<Vec<_>>>()?)
}

/// Rebase on every turn, so going backwards never refills a minute or adds time to a pending hold.
fn advance(tx: &Transaction, now: Time) -> Result<i64> {
    Ok(tx.query_row(
        "INSERT INTO diagnostic_clock VALUES (1, ?1, 0) ON CONFLICT(singleton) DO UPDATE
         SET elapsed = elapsed + max(0, excluded.seen - seen), seen = excluded.seen RETURNING elapsed",
        [now.0],
        |r| r.get(0),
    )?)
}

fn reserve(tx: &Transaction, elapsed: i64) -> Result<bool> {
    Ok(tx.execute(
        "INSERT INTO diagnostic_budgets VALUES (?1, ?2, 1) ON CONFLICT(event) DO UPDATE
         SET lines = CASE WHEN ends <= ?3 THEN 1 ELSE lines + 1 END,
             ends = CASE WHEN ends <= ?3 THEN excluded.ends ELSE ends END
         WHERE ends <= ?3 OR lines < ?4",
        params![APP.event, elapsed + MINUTE, elapsed, log::LINES_A_MINUTE],
    )? == 1)
}

fn hold(tx: &Transaction, digest: &[u8; 32], fields: &str, now: Time) -> Result<bool> {
    let elapsed = advance(tx, now)?;
    // An alarm may be late. A quiet key whose deadline has passed cannot hide a new first line.
    tx.execute(
        "DELETE FROM diagnostic_repeats WHERE event = ?1 AND digest = ?2 AND repeats = 0 AND due <= ?3",
        (APP.event, digest, elapsed),
    )?;
    if tx.execute(
        "UPDATE diagnostic_repeats SET repeats = min(?1, repeats + 1), fields = ?2 WHERE event = ?3 AND digest = ?4",
        params![MAX, fields, APP.event, digest],
    )? > 0
    {
        return Ok(false);
    }
    let keys: usize = tx.query_row("SELECT count(*) FROM diagnostic_repeats WHERE digest != x''", [], |r| r.get(0))?;
    if keys >= log::KEYS || !reserve(tx, elapsed)? {
        tx.execute(
            "INSERT INTO diagnostic_repeats VALUES (?1, x'', ?2, ?3, ?4, 1, NULL)
             ON CONFLICT(event, digest) DO UPDATE SET repeats = min(?5, repeats + 1)",
            params![APP.event, now.0, MINUTE, elapsed + MINUTE, MAX],
        )?;
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO diagnostic_repeats VALUES (?1, ?2, ?3, ?4, ?5, 0, NULL)",
        params![APP.event, digest, now.0, MINUTE, elapsed + MINUTE],
    )?;
    Ok(true)
}

/// Discard quiet or malformed holds before reserving a line. A failed storage read still aborts the batch.
fn repeat_line(row: &Row, others: bool, assets: &[&'static str], now: Time) -> QueryResult<Option<String>> {
    let count: i64 = row.get(5)?;
    if count == 0 || row.get::<_, String>(1)? != APP.event {
        return Ok(None);
    }
    let since = Time(row.get(3)?);
    let counted = |saved| log::counted(saved, assets, count as u64, since, now);
    Ok(match (others, row.optional_text(6)?) {
        (true, None) => counted(None),
        (false, Some(fields)) => serde_json::from_str(&fields).ok().and_then(|saved| counted(Some(saved))),
        _ => None,
    })
}

fn due(tx: &Transaction, now: Time, assets: &[&'static str]) -> Result<(Vec<String>, Option<Time>)> {
    if !tx.prepare_cached("SELECT 1 FROM diagnostic_clock")?.exists([])? {
        return Ok((Vec::new(), None));
    }
    let elapsed = advance(tx, now)?;
    tx.execute("DELETE FROM diagnostic_budgets WHERE ends <= ?1", [elapsed])?;
    let mut selected = tx
        .prepare_cached(
            "SELECT rowid, event, digest = x'', since, wait_ms, repeats, fields FROM diagnostic_repeats
         WHERE due <= ?1 ORDER BY due LIMIT ?2",
        )?
        .query([elapsed, BATCH])?;
    let mut lines = Vec::new();
    while let Some(row) = selected.next()? {
        let id: i64 = row.get(0)?;
        let others: bool = row.get(2)?;
        let Some(line) = repeat_line(&row, others, assets, now)? else {
            tx.execute("DELETE FROM diagnostic_repeats WHERE rowid = ?1", [id])?;
            continue;
        };
        // As on native, the one overflow count has its own allowance.
        if !others && !reserve(tx, elapsed)? {
            tx.execute(
                "UPDATE diagnostic_repeats SET due = (SELECT ends FROM diagnostic_budgets WHERE event = ?1)
                        WHERE rowid = ?2",
                (APP.event, id),
            )?;
            continue;
        }
        lines.push(line);
        let wait = (row.get::<_, i64>(4)? * 10).min(60 * MINUTE);
        tx.execute(
            "UPDATE diagnostic_repeats SET since = ?1, wait_ms = ?2, due = ?3, repeats = 0, fields = NULL
                    WHERE rowid = ?4",
            [now.0, wait, elapsed + wait, id],
        )?;
    }
    let next: Option<i64> = tx.query_row(
        "SELECT min(deadline) FROM (SELECT min(due) AS deadline FROM diagnostic_repeats
         UNION ALL SELECT min(ends) FROM diagnostic_budgets)",
        [],
        |r| r.get(0),
    )?;
    let wake = match next {
        Some(at) => Some(Time(now.0 + if at <= elapsed { 1000 } else { at - elapsed })),
        None => {
            tx.execute("DELETE FROM diagnostic_clock", [])?;
            None
        }
    };
    Ok((lines, wake))
}
