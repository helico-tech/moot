//! The entry Worker owns one request across all its object calls. No process log or task-local state.
mod line;
mod policy;
mod table;
mod values;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use moot_api::{AskedHow, ErrorCode, Number, Time};

use crate::{Clock, input, report, row, secrets, settings::Config};
use line::{Field, Row, via};
pub(crate) use line::{KEYS, LINES_A_MINUTE, NUMBERS, PROBLEMS};
pub use line::{Level, Levels};
pub use policy::Policy;
pub use table::{PARTS, event};
pub(crate) use values::Own;
use values::{Cause, Host, Value, Who};

/// Only the event table constructs a record. The host never supplies a message or a field map.
struct Record {
    row: &'static Row,
    fields: Vec<Field>,
}

pub struct Request {
    number: Option<Number>,
    began: Time,
    op: &'static str,
    via: &'static str,
    levels: Levels,
    slow: Option<Duration>,
    configured: bool,
}

impl Request {
    pub fn begin(config: Option<&Config>, op: Option<&str>, workspace: bool, post: bool, how: AskedHow) -> Self {
        // A failed fill can have written partial bytes. Keep the request for its failure line, never those bytes.
        let mut bytes = [0; 8];
        let number = getrandom::fill(&mut bytes).ok().map(|()| Number::of(u64::from_le_bytes(bytes)));
        let pattern = if workspace { "/{workspace}/api/v1/{op}" } else { "/api/v1/{op}" };
        let op = match op {
            None => "/{*page}",
            Some(id) if post => row::find(id).map_or(pattern, |row| row.id),
            Some(_) => pattern,
        };
        Self {
            number,
            began: Clock.now(),
            op,
            via: via(how),
            levels: config.map(|c| c.log).unwrap_or_default(),
            slow: config.and_then(|c| c.log_slow),
            configured: config.is_some(),
        }
    }

    pub fn number(&self) -> Option<Number> {
        self.number
    }

    /// Reapply the entry's own floor. An old or unrecognized reply cannot lower it.
    pub fn temporary(&mut self, log: &str, slow: &str, expires: Time) {
        if Clock.now() < expires
            && let Ok(extra) = Policy::wish(log, slow)
        {
            let effective = Policy { levels: self.levels, slow: self.slow }.raised(extra);
            self.levels = effective.levels;
            self.slow = effective.slow;
        }
    }

    /// Consume the request once. Do not invent database or wait times for remote turns.
    pub fn finish(self, status: u16, code: Option<&str>, field: Option<&str>) -> Option<String> {
        use event::http;
        let now = Clock.now();
        let took = Duration::from_millis(now.0.saturating_sub(self.began.0).max(0) as u64);
        let ms = took.as_millis() as f64;
        let record: Record = match status {
            503 => http::unavailable {
                ms: Some(ms),
                db_ms: None,
                waited_ms: None,
                held_by: None,
                cause: if self.configured { "unavailable" } else { "invalid settings" }.into(),
            }
            .into(),
            500.. => {
                http::failed { ms: Some(ms), db_ms: None, waited_ms: None, held_by: None, cause: "internal".into() }
                    .into()
            }
            _ if self.slow.is_some_and(|most| took >= most) => {
                http::slow { ms, db_ms: None, waited_ms: None, held_by: None }.into()
            }
            400.. => {
                let error = code
                    .and_then(ErrorCode::named)
                    .filter(|e| e.status() == status)
                    .or_else(|| ErrorCode::ALL.into_iter().find(|e| e.status() == status));
                let code = error.map_or("other", ErrorCode::word);
                http::refused { code, field: field.and_then(input::known) }.into()
            }
            _ => http::request { code: "ok", ms, db_ms: None, waited_ms: None, seq: None }.into(),
        };
        record.json(now, self.levels, |fields| {
            line::put(fields, true, "op", &self.op.into());
            line::put(fields, true, "via", &self.via.into());
            line::put(fields, true, "request", &self.number.into());
        })
    }
}

impl Record {
    fn json(self, now: Time, levels: Levels, context: impl FnOnce(&mut String)) -> Option<String> {
        if !levels.allows(self.row) {
            return None;
        }
        let mut fields = String::new();
        for (name, value) in self.fields {
            line::put(&mut fields, true, name, &value);
        }
        context(&mut fields);
        let mut json = String::new();
        line::json(&mut json, stamp(now), self.row, &fields).ok()?;
        Some(json)
    }
}

impl event::server::log_changed {
    pub fn line(self, now: Time, levels: Levels, number: Number, how: AskedHow) -> Option<String> {
        Record::from(self).json(now, levels, |fields| {
            line::put(fields, true, "op", &"server.set_log".into());
            line::put(fields, true, "via", &via(how).into());
            line::put(fields, true, "request", &number.into());
        })
    }
}

fn stamp(now: Time) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(now.0.max(0) as u64)
}

/// The private fixture inspects these views. Only `saved` may be written to the database.
#[derive(serde::Serialize)]
pub struct Report {
    pub(crate) key: String,
    shared: String,
    problem: String,
    pub(crate) line: Option<String>,
    #[serde(skip)]
    pub(crate) saved: Saved,
}

/// No line, account, request context, build or asset name. Decode through the allowlists again.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Saved {
    kind: String,
    page: String,
    error: String,
    version: String,
    answer_request: Option<Number>,
    position: Option<([u8; 32], u32, u32)>,
}

impl Saved {
    fn record(self, assets: &[&'static str]) -> Option<Record> {
        let Self { kind, page, error, version, answer_request, position } = self;
        let input = moot_api::ReportFailure {
            kind,
            page,
            error,
            version,
            request: answer_request,
            location: None,
            build: None,
        };
        let mut failure = report::fields(input, |_| None).ok()?;
        failure.at = position.and_then(|(digest, line, column)| {
            let file = assets.iter().find(|file| secrets::hash(file) == digest)?;
            Some(Own::asset(file, line, column))
        });
        Some(failure.record())
    }

    pub(crate) fn problem(self) -> Option<String> {
        let record = self.record(&[])?;
        Some(format!("{}{}", record.row.says, line::problem(&record.fields)))
    }
}

pub(crate) const APP: &Row = &event::app::failed::ROW;

pub(crate) fn counted(
    saved: Option<Saved>,
    assets: &[&'static str],
    count: u64,
    since: Time,
    now: Time,
) -> Option<String> {
    let (name, mut fields) = match saved {
        None => ("others", String::new()),
        Some(saved) => ("count", APP.shared(&saved.record(assets)?.fields, true)),
    };
    line::counted(&mut fields, true, name, count, stamp(since));
    let mut json = String::new();
    line::json(&mut json, stamp(now), APP, &fields).ok()?;
    Some(json)
}

impl event::app::failed {
    fn record(self) -> Record {
        let mut record = Record::from(self);
        record.fields.push(("op", "client.report".into()));
        record
    }

    pub fn report(self, now: Time, levels: Levels, account: i64, number: Number) -> Report {
        let saved = Saved {
            kind: self.kind.into(),
            page: self.page.into(),
            error: self.error.into(),
            version: self.version.into(),
            answer_request: self.answer_request,
            position: self.at.as_ref().and_then(|at| {
                let text = at.to_string();
                let (name, line, column) = report::position(&text)?;
                Some((secrets::hash(name), line, column))
            }),
        };
        let record = self.record();
        let key = record.row.key(&record.fields);
        let shared = record.row.shared(&record.fields, true);
        let problem = line::problem(&record.fields);
        let line = record.json(now, levels, |fields| {
            line::put(fields, true, "via", &via(AskedHow::Web).into());
            line::put(fields, true, "account", &account.into());
            line::put(fields, true, "request", &number.into());
        });
        Report { key, shared, problem, line, saved }
    }
}
