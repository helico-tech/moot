//! The Server keeps bounded problem history independently of the level. Log lines leave only after commit.
use moot_api::{Number, Problem, Time};

use super::{Error, Kind, OptionalExtension, QueryResult, Result, Row, Store, Transaction, params};
use crate::log::{self, APP, Report, Saved};
use crate::secrets;

const MINUTE: i64 = 60_000;
const MAX: i64 = (1 << 53) - 1;
const BATCH: i64 = 32;

/// One postcommit observation, never a body, a URL or an arbitrary log field.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebhookReport {
    pub key: super::lifecycle::Key,
    pub run: i64,
    pub number: Option<Number>,
    pub webhook: i64,
    pub events: Vec<log::WebhookEvent>,
}

impl Store {
    /// A separate transaction after admission. The host drops a failed observation, never retries the caller.
    pub fn record_report(&self, mut report: Report, number: Number, now: Time) -> Result<Report> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        let send = self.write(
            |tx, _| {
                let item = Observation {
                    row: APP,
                    key: &report.key,
                    saved: &report.saved,
                    number: Some(number),
                    enabled: report.line.is_some(),
                };
                note(tx, item, now)
            },
            |_| {},
        )?;
        if !send {
            report.line = None;
        }
        Ok(report)
    }

    /// Never change the current run from a delayed entry observation. The binding checks the
    /// Server's deployment and this transaction checks the committed version and generation.
    pub fn record_http(&self, observation: log::HttpObservation, version: [u8; 32], now: Time) -> Result<bool> {
        if self.kind() != Kind::Server || observation.version != version {
            return Err(Error::WrongSchema);
        }
        let (row, key) = observation.http.group().ok_or(Error::Value)?;
        let saved = Saved::Http(observation.http);
        let item = Observation {
            row,
            key: &key,
            saved: &saved,
            number: Some(observation.number),
            enabled: observation.enabled,
        };
        self.write(
            |tx, _| {
                super::temporary_log::observe(tx, version, observation.generation, now)?;
                note(tx, item, now)
            },
            |_| {},
        )
    }

    /// Admission or the failed use write has already finished. Only a committed observation
    /// can send a line. Unlike warnings, wrong-key info lines never enter problem history.
    pub fn record_credential(
        &self,
        run: &super::LogRun,
        base: log::Policy,
        call: &log::CredentialCall,
        event: log::CredentialEvent,
        now: Time,
    ) -> Result<Option<String>> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(
            |tx, _| {
                let levels = run.observed_levels(tx, base, now)?;
                let (saved, row, key, line) = call.observation(event, now, levels).ok_or(Error::Value)?;
                let item = Observation { row, key: &key, saved: &saved, number: call.number, enabled: line.is_some() };
                Ok(if note(tx, item, now)? { line } else { None })
            },
            |_| {},
        )
    }

    /// Count wrong keys after lookup, even when the kind's admission bucket was empty.
    /// A failed diagnostic write must not change the result of that admission.
    pub fn record_address(
        &self,
        run: &super::LogRun,
        base: log::Policy,
        ip: std::net::IpAddr,
        event: log::AddressEvent,
        now: Time,
    ) -> Result<Option<String>> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(
            |tx, _| {
                let levels = run.observed_levels(tx, base, now)?;
                let warning = match event {
                    log::AddressEvent::WrongKey => {
                        let elapsed = advance(tx, now)?;
                        let Some(tries) = guess(tx, &secrets::hash(&ip.to_string()), elapsed)? else {
                            return Ok(None);
                        };
                        log::AddressWarning::Guessing { tries }
                    }
                    log::AddressEvent::Limited(limit) => log::AddressWarning::Limited { limit: limit.word().into() },
                };
                let Some((row, key, line)) = warning.observation(ip, now, levels) else { return Ok(None) };
                let saved = Saved::Address(warning);
                let item = Observation { row, key: &key, saved: &saved, number: None, enabled: line.is_some() };
                Ok(if note(tx, item, now)? { line } else { None })
            },
            |_| {},
        )
    }

    /// Redirects have no numbered HTTP operation. Never save a URL, identity or provider response.
    pub fn record_auth(
        &self,
        run: &super::LogRun,
        base: log::Policy,
        failure: log::AuthFailure,
        call: Option<&log::CredentialCall>,
        now: Time,
    ) -> Result<Option<String>> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(
            |tx, _| {
                let levels = run.observed_levels(tx, base, now)?;
                let (saved, row, key, line) = failure.observation(now, levels, call).ok_or(Error::Value)?;
                let item = Observation {
                    row,
                    key: &key,
                    saved: &saved,
                    number: call.and_then(|call| call.number),
                    enabled: line.is_some(),
                };
                Ok(if note(tx, item, now)? { line } else { None })
            },
            |_| {},
        )
    }

    pub fn record_push(
        &self,
        run: &super::LogRun,
        base: log::Policy,
        key: Option<&super::lifecycle::Key>,
        warning: log::PushWarning,
        now: Time,
    ) -> Result<Option<String>> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(
            |tx, _| {
                if let Some(key) = key
                    && super::lifecycle::delivery_active(tx, key)? != Some(true)
                {
                    return Err(Error::Value);
                }
                let levels = run.observed_levels(tx, base, now)?;
                let (saved, row, key, line) = warning.observation(now, levels).ok_or(Error::Value)?;
                let item = Observation { row, key: &key, saved: &saved, number: None, enabled: line.is_some() };
                Ok(if note(tx, item, now)? { line } else { None })
            },
            |_| {},
        )
    }

    pub fn record_webhook(
        &self,
        run: &super::LogRun,
        base: log::Policy,
        report: WebhookReport,
        now: Time,
    ) -> Result<Vec<String>> {
        if self.kind() != Kind::Server || report.events.len() > 3 || report.run != run.http_context().generation {
            return Err(Error::Value);
        }
        self.write(
            |tx, _| {
                if super::lifecycle::delivery_active(tx, &report.key)? != Some(true) {
                    return Err(Error::Value);
                }
                let levels = run.observed_levels(tx, base, now)?;
                let mut lines = Vec::new();
                for event in report.events {
                    let (saved, row, key, line) = event
                        .observation(report.key.id, report.webhook, report.number, now, levels)
                        .ok_or(Error::Value)?;
                    let item =
                        Observation { row, key: &key, saved: &saved, number: report.number, enabled: line.is_some() };
                    if row.level == log::Level::Debug || note(tx, item, now)? {
                        lines.extend(line);
                    }
                }
                Ok(lines)
            },
            |_| {},
        )
    }

    /// One committed prefix, at most one observation per affected webhook. Never accept a
    /// report delayed across a workspace closure or replacement.
    pub fn record_lost(
        &self,
        run: &super::LogRun,
        base: log::Policy,
        key: &super::lifecycle::Key,
        rows: Vec<(i64, i64, Option<i64>)>,
        now: Time,
    ) -> Result<Vec<String>> {
        if self.kind() != Kind::Server || rows.len() > crate::webhooks::MOST as usize {
            return Err(Error::WrongSchema);
        }
        self.write(
            |tx, _| {
                if super::lifecycle::delivery_active(tx, key)? != Some(true) {
                    return Err(Error::Value);
                }
                let levels = run.observed_levels(tx, base, now)?;
                let mut lines = Vec::new();
                for (workspace, webhook, events) in rows {
                    if workspace != key.id {
                        return Err(Error::Value);
                    }
                    let lost = log::event::hook::lost { workspace, webhook, events };
                    let (saved, row, key, line) = lost.observation(now, levels).ok_or(Error::Value)?;
                    let item = Observation { row, key: &key, saved: &saved, number: None, enabled: line.is_some() };
                    if note(tx, item, now)? {
                        lines.extend(line);
                    }
                }
                Ok(lines)
            },
            |_| {},
        )
    }

    /// Drain a bounded batch before any remote repair. The returned deadline competes with the other Server work.
    pub fn due_reports(&self, now: Time, assets: &[&'static str]) -> Result<(Vec<String>, Option<Time>)> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(|tx, _| due(tx, now, assets), |_| {})
    }
}

struct Observation<'a> {
    row: &'static log::Row,
    key: &'a str,
    saved: &'a Saved,
    number: Option<Number>,
    enabled: bool,
}

/// The cursor is a new sequence on every occurrence, even at the same or a lower wall time.
fn note(tx: &Transaction, item: Observation<'_>, now: Time) -> Result<bool> {
    let Observation { row, key, saved, number, enabled } = item;
    let digest = &secrets::hash(key);
    let fields = serde_json::to_string(saved)?;
    if row.level > log::Level::Warn {
        return if enabled { hold(tx, row, digest, &fields, now) } else { Ok(false) };
    }
    let (first, last, count, mut requests): (i64, i64, i64, Vec<Number>) = tx
        .query_row(
            "SELECT first_at, last_at, occurrences, requests FROM diagnostic_problems WHERE event = ?1 AND digest = ?2",
            (row.event, digest),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.json(3)?)),
        )
        .optional()?
        .unwrap_or((now.0, now.0, 0, Vec::new()));
    requests.extend(number);
    requests.drain(..requests.len().saturating_sub(log::NUMBERS));
    tx.execute(
        "INSERT OR REPLACE INTO diagnostic_problems(event, digest, first_at, last_at, occurrences, fields, requests)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            row.event,
            digest,
            first,
            last.max(now.0),
            (count + 1).min(MAX),
            &fields,
            serde_json::to_string(&requests)?
        ],
    )?;
    if count == 0 {
        tx.execute(
            "DELETE FROM diagnostic_problems WHERE seq = (SELECT seq FROM diagnostic_problems
             WHERE event = ?1 ORDER BY seq DESC LIMIT 1 OFFSET ?2)",
            (row.event, log::PROBLEMS as i64),
        )?;
    }
    if !enabled {
        return Ok(false);
    }
    hold(tx, row, digest, &fields, now)
}

pub fn problems(tx: &Transaction) -> Result<Vec<(i64, Problem)>> {
    let mut statement = tx.prepare_cached(
        "SELECT seq, first_at, last_at, occurrences, fields, requests, event FROM diagnostic_problems
         ORDER BY seq DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([(log::DIAGNOSTICS.len() * log::PROBLEMS) as i64], |r| {
        let row = log::diagnostic(&r.text(6)?).ok_or(super::QueryError::Value)?;
        let fields: Saved = r.json(4)?;
        let requests: Vec<Number> = r.json(5)?;
        if requests.len() > log::NUMBERS {
            return Err(super::QueryError::Value);
        }
        Ok((
            r.get(0)?,
            Problem {
                event: row.event.into(),
                level: row.level.word().into(),
                first_at: Time(r.get(1)?),
                last_at: Time(r.get(2)?),
                count: r.get::<_, i64>(3)? as u64,
                line: fields.problem(row).ok_or(super::QueryError::Value)?,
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

const DROP_GUESSES: &str = "DELETE FROM diagnostic_guesses WHERE rowid IN
    (SELECT rowid FROM diagnostic_guesses WHERE ends <= ?1 ORDER BY ends LIMIT ?2)";

/// Start at the first wrong key, not at a wall-clock boundary. Never pool excess addresses.
fn guess(tx: &Transaction, digest: &[u8; 32], elapsed: i64) -> Result<Option<u32>> {
    let ends = elapsed + 10 * MINUTE;
    if let Some(tries) = tx
        .query_row(
            "UPDATE diagnostic_guesses SET tries = CASE WHEN ends <= ?1 THEN 1 ELSE min(4294967295, tries + 1) END,
         ends = CASE WHEN ends <= ?1 THEN ?2 ELSE ends END WHERE digest = ?3 RETURNING tries",
            (elapsed, ends, digest),
            |r| r.get(0),
        )
        .optional()?
    {
        return Ok(Some(tries));
    }
    tx.execute(DROP_GUESSES, [elapsed, 8])?;
    if tx.query_row("SELECT count(*) FROM diagnostic_guesses", [], |r| r.get::<_, usize>(0))? < log::KEYS {
        tx.execute("INSERT INTO diagnostic_guesses (digest, ends, tries) VALUES (?1, ?2, 1)", (digest, ends))?;
    }
    Ok(None)
}

fn reserve(tx: &Transaction, row: &log::Row, elapsed: i64) -> Result<bool> {
    Ok(tx.execute(
        "INSERT INTO diagnostic_budgets VALUES (?1, ?2, 1) ON CONFLICT(event) DO UPDATE
         SET lines = CASE WHEN ends <= ?3 THEN 1 ELSE lines + 1 END,
             ends = CASE WHEN ends <= ?3 THEN excluded.ends ELSE ends END
         WHERE ends <= ?3 OR lines < ?4",
        params![row.event, elapsed + MINUTE, elapsed, log::LINES_A_MINUTE],
    )? == 1)
}

fn hold(tx: &Transaction, row: &log::Row, digest: &[u8; 32], fields: &str, now: Time) -> Result<bool> {
    let elapsed = advance(tx, now)?;
    let full = if !row.holds() {
        false
    } else {
        // An alarm may be late. A quiet key whose deadline has passed cannot hide a new first line.
        tx.execute(
            "DELETE FROM diagnostic_repeats WHERE event = ?1 AND digest = ?2 AND repeats = 0 AND due <= ?3",
            (row.event, digest, elapsed),
        )?;
        let updated = tx.execute(
            "UPDATE diagnostic_repeats SET repeats = min(?1, repeats + 1), fields = ?2 WHERE event = ?3 AND digest = ?4",
            params![MAX, fields, row.event, digest],
        )?;
        if updated > 0 {
            return Ok(false);
        }
        let keys: usize =
            tx.query_row("SELECT count(*) FROM diagnostic_repeats WHERE digest != x''", [], |r| r.get(0))?;
        keys >= log::KEYS
    };
    if full || !reserve(tx, row, elapsed)? {
        // Unlike a general flood, an address warning can never stand for several addresses.
        if row.event == "auth.guessing" || row.event == "http.limited" {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO diagnostic_repeats VALUES (?1, x'', ?2, ?3, ?4, 1, NULL)
             ON CONFLICT(event, digest) DO UPDATE SET repeats = min(?5, repeats + 1)",
            params![row.event, now.0, MINUTE, elapsed + MINUTE, MAX],
        )?;
        return Ok(false);
    }
    if row.holds() {
        tx.execute(
            "INSERT INTO diagnostic_repeats VALUES (?1, ?2, ?3, ?4, ?5, 0, NULL)",
            params![row.event, digest, now.0, MINUTE, elapsed + MINUTE],
        )?;
    }
    Ok(true)
}

/// Discard quiet or malformed holds before reserving a line. A failed storage read still aborts the batch.
fn repeat_line(
    row: &Row,
    others: bool,
    assets: &[&'static str],
    now: Time,
) -> QueryResult<Option<(&'static log::Row, String)>> {
    let Some(event) = log::repeat(&row.text(1)?) else { return Ok(None) };
    let count: i64 = row.get(5)?;
    if count == 0 {
        return Ok(None);
    }
    let since = Time(row.get(3)?);
    let counted = |saved| log::counted(event, saved, assets, count as u64, since, now).map(|line| (event, line));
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
    tx.execute(DROP_GUESSES, [elapsed, BATCH])?;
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
        let Some((event, line)) = repeat_line(&row, others, assets, now)? else {
            tx.execute("DELETE FROM diagnostic_repeats WHERE rowid = ?1", [id])?;
            continue;
        };
        // As on native, the one overflow count has its own allowance.
        if !others && !reserve(tx, event, elapsed)? {
            tx.execute(
                "UPDATE diagnostic_repeats SET due = (SELECT ends FROM diagnostic_budgets WHERE event = ?1)
                        WHERE rowid = ?2",
                (event.event, id),
            )?;
            continue;
        }
        lines.push(line);
        // Drain an older build's unkeyed hold once, without starting another window.
        if !others && !event.holds() {
            tx.execute("DELETE FROM diagnostic_repeats WHERE rowid = ?1", [id])?;
            continue;
        }
        let wait = (row.get::<_, i64>(4)? * 10).min(60 * MINUTE);
        tx.execute(
            "UPDATE diagnostic_repeats SET since = ?1, wait_ms = ?2, due = ?3, repeats = 0, fields = NULL
                    WHERE rowid = ?4",
            [now.0, wait, elapsed + wait, id],
        )?;
    }
    let next: Option<i64> = tx.query_row(
        "SELECT min(deadline) FROM (SELECT min(due) AS deadline FROM diagnostic_repeats
         UNION ALL SELECT min(ends) FROM diagnostic_budgets
         UNION ALL SELECT min(ends) FROM diagnostic_guesses)",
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
