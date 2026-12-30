//! The entry Worker owns one request across all its object calls. No process log or task-local state.
mod line;
mod table;
mod values;

use std::time::{Duration, UNIX_EPOCH};

use moot_api::{AskedHow, ErrorCode, Number, Time};

use crate::{Clock, input, row, settings::Config};
use line::{Field, Row, via};
pub use line::{Level, Levels};
pub use table::{PARTS, event};
use values::{Cause, Host, Own, Value, Who};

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
        if !self.levels.allows(record.row) {
            return None;
        }
        let mut fields = String::new();
        for (name, value) in record.fields {
            line::put(&mut fields, true, name, &value);
        }
        line::put(&mut fields, true, "op", &self.op.into());
        line::put(&mut fields, true, "via", &self.via.into());
        line::put(&mut fields, true, "request", &self.number.into());
        let mut json = String::new();
        let at = UNIX_EPOCH + Duration::from_millis(now.0.max(0) as u64);
        line::json(&mut json, at, record.row, &fields).ok()?;
        Some(json)
    }
}
