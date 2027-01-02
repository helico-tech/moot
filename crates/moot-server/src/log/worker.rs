//! The entry Worker owns one request across all its object calls. No process log or task-local state.
mod credential;
pub(crate) use credential::AddressWarning;
pub use credential::{AddressEvent, AuthFailure, CredentialCall, CredentialEvent};
mod line;
mod policy;
mod table;
mod values;
mod webhook;
pub use webhook::{WebhookAnswer, WebhookEvent};

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use moot_api::{AskedHow, ErrorCode, Number, Time};

use crate::{Clock, input, report, row, secrets, settings::Config};
pub(crate) use line::Row;
use line::{Field, via};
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

    pub fn incoming(&mut self) {
        self.op = "/{workspace}/hooks/{token}";
        self.via = "hook";
    }

    pub fn mcp(&mut self, workspace: bool) {
        self.op = if workspace { "/{workspace}/mcp" } else { "/mcp" };
        self.via = via(AskedHow::Mcp);
    }

    // Only the resolved row returned by Server can replace the transport pattern.
    pub fn tool(&mut self, op: &str) {
        if let Some(row) = row::find(op).filter(|row| row.right.is_some()) {
            self.op = row.id;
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

    pub fn health_failed(&self, step: &str) -> Option<String> {
        let step = ["server_call", "server_probe", "server_write", "workspace_probe", "directory", "clock", "deadline"]
            .into_iter()
            .find(|word| *word == step)?;
        let record = Record::from(event::server::health_failed { step });
        record.json(Clock.now(), self.levels, |fields| {
            line::put(fields, true, "request", &self.number.into());
        })
    }

    /// Waiting for a client's JSON body is not time spent handling the operation.
    pub fn apart(&mut self, ms: i64) {
        self.began.0 = self.began.0.saturating_add(ms.max(0));
    }

    /// Consume the request once. Do not invent database or wait times for remote turns.
    pub fn finish(
        self,
        status: u16,
        code: Option<&str>,
        field: Option<&str>,
        context: Option<HttpContext>,
    ) -> (Option<String>, Option<String>) {
        use event::http;
        let now = Clock.now();
        let elapsed = now.0.saturating_sub(self.began.0).max(0);
        let ms = elapsed as f64;
        let problem = match status {
            503 => Some(HttpKind::Unavailable),
            500.. => Some(HttpKind::Failed),
            _ if self.slow.is_some_and(|most| Duration::from_millis(elapsed as u64) >= most) => Some(HttpKind::Slow),
            _ => None,
        };
        let context = context.filter(|_| self.configured && problem.is_some());
        let record: Record = match (problem, status) {
            (Some(kind), _) => kind.record(ms, self.configured),
            (None, 400..) => {
                let error = code
                    .and_then(ErrorCode::named)
                    .filter(|e| e.status() == status)
                    .or_else(|| ErrorCode::ALL.into_iter().find(|e| e.status() == status));
                let code = error.map_or("other", ErrorCode::word);
                http::refused { code, field: field.and_then(input::known) }.into()
            }
            _ => http::request { code: "ok", ms, db_ms: None, waited_ms: None, seq: None }.into(),
        };
        let line = record.json(now, self.levels, |fields| {
            line::put(fields, true, "op", &self.op.into());
            line::put(fields, true, "workspace", &context.as_ref().and_then(|c| c.workspace).into());
            line::put(fields, true, "via", &self.via.into());
            line::put(fields, true, "user", &context.as_ref().and_then(|c| c.user).into());
            line::put(fields, true, "account", &context.as_ref().and_then(|c| c.account).into());
            line::put(fields, true, "request", &self.number.into());
        });
        let observation = context.and_then(|context| {
            let http = Http { kind: problem?, op: self.op.into(), workspace: context.workspace, ms: elapsed };
            serde_json::to_string(&HttpObservation {
                version: context.version,
                generation: context.generation,
                number: self.number?,
                http,
                enabled: line.is_some(),
            })
            .ok()
        });
        (line, observation)
    }
}

/// Private return path from the Server. Only individual warning and error lines can name a caller.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpContext {
    pub version: [u8; 32],
    pub generation: i64,
    pub workspace: Option<i64>,
    pub user: Option<i64>,
    pub account: Option<i64>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum HttpKind {
    Failed,
    Unavailable,
    Slow,
}

impl HttpKind {
    fn record(self, ms: f64, configured: bool) -> Record {
        use event::http;
        match self {
            Self::Unavailable => http::unavailable {
                ms: Some(ms),
                db_ms: None,
                waited_ms: None,
                held_by: None,
                cause: if configured { "unavailable" } else { "invalid settings" }.into(),
            }
            .into(),
            Self::Failed => {
                http::failed { ms: Some(ms), db_ms: None, waited_ms: None, held_by: None, cause: "internal".into() }
                    .into()
            }
            Self::Slow => http::slow { ms, db_ms: None, waited_ms: None, held_by: None }.into(),
        }
    }
}

/// A separate RPC after the response. No line, caller, path, via or untrusted cause.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpObservation {
    pub(crate) version: [u8; 32],
    pub(crate) generation: i64,
    pub(crate) number: Number,
    pub(crate) http: Http,
    pub(crate) enabled: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Http {
    kind: HttpKind,
    op: String,
    workspace: Option<i64>,
    ms: i64,
}

impl Http {
    fn record(&self) -> Option<Record> {
        if !(0..=9_007_199_254_740_991).contains(&self.ms) {
            return None;
        }
        let op = match row::find(&self.op) {
            Some(op) => {
                if self.workspace.is_some_and(|id| {
                    op.scope != moot_api::Scope::Workspace || !(1..=9_007_199_254_740_991).contains(&id)
                }) {
                    return None;
                }
                op.id
            }
            None if self.workspace.is_none() && self.op == "/api/v1/{op}" => "/api/v1/{op}",
            None if self.workspace.is_none() && self.op == "/{workspace}/api/v1/{op}" => "/{workspace}/api/v1/{op}",
            _ => return None,
        };
        let mut record = self.kind.record(self.ms as f64, true);
        record.fields.extend([("op", op.into()), ("workspace", self.workspace.into())]);
        Some(record)
    }

    pub(crate) fn group(&self) -> Option<(&'static Row, String)> {
        let record = self.record()?;
        Some((record.row, record.row.key(&record.fields)))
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

impl event::action::done {
    /// A committed Server action has its own op and is never held back by a repeat or line budget.
    pub fn line(self, now: Time, levels: Levels, request: Option<(Number, AskedHow)>) -> Option<String> {
        Record::from(self).json(now, levels, |fields| {
            if let Some((number, how)) = request {
                line::put(fields, true, "via", &via(how).into());
                line::put(fields, true, "request", &number.into());
            }
        })
    }
}

impl event::server::check_failed {
    pub fn line(self, now: Time, levels: Levels) -> Option<String> {
        Record::from(self).json(now, levels, |_| {})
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

/// Only the filtered line leaves Wasm. The local fixture can also inspect the grouping views.
#[cfg_attr(feature = "worker-checks", derive(serde::Serialize))]
pub struct Report {
    pub(crate) key: String,
    #[cfg(feature = "worker-checks")]
    shared: String,
    #[cfg(feature = "worker-checks")]
    problem: String,
    pub line: Option<String>,
    #[cfg_attr(feature = "worker-checks", serde(skip))]
    pub(crate) saved: Saved,
}

/// No line, account, request context, build or asset name. Decode through the allowlists again.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Browser {
    kind: String,
    page: String,
    error: String,
    version: String,
    answer_request: Option<Number>,
    position: Option<([u8; 32], u32, u32)>,
}

impl Browser {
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
}

/// Preserve the existing browser payload format across upgrades.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum Saved {
    Browser(Browser),
    Http(Http),
    Credential(credential::SavedCredential),
    Address(AddressWarning),
    Provider(credential::ProviderFailure),
    Refusal(credential::Refusal),
    Webhook(webhook::SavedWebhook),
    Lost { workspace: i64, webhook: i64, events: Option<i64> },
    Push { workspace: i64, service: String, reason: String, status: Option<i64> },
    Dropped { workspace: i64, pushes: i64 },
    Down { service: String, reason: String, browsers: i64 },
    Recovered { service: String, failed: i64 },
}

impl Saved {
    fn record(self, row: &Row, assets: &[&'static str]) -> Option<Record> {
        let record = match self {
            Self::Browser(browser) => browser.record(assets)?,
            Self::Http(http) => http.record()?,
            Self::Credential(saved) => saved.record()?,
            Self::Address(saved) => saved.record()?,
            Self::Provider(saved) => saved.record()?,
            Self::Refusal(saved) => saved.record()?,
            Self::Webhook(saved) => saved.record()?,
            Self::Lost { workspace, webhook, events } => lost(workspace, webhook, events)?,
            Self::Push { workspace, service, reason, status } => push(workspace, &service, &reason, status)?,
            Self::Dropped { workspace, pushes } => dropped(workspace, pushes)?,
            Self::Down { service, reason, browsers } => down(&service, &reason, browsers)?,
            Self::Recovered { service, failed } => recovered(&service, failed)?,
        };
        (record.row.event == row.event).then_some(record)
    }

    pub(crate) fn problem(self, row: &Row) -> Option<String> {
        let record = self.record(row, &[])?;
        Some(format!("{}{}", record.row.says, line::problem(&record.fields)))
    }
}

fn push_service(service: &str) -> Option<&'static str> {
    crate::push_protocol::SERVICES.into_iter().map(|name| name.trim_start_matches('.')).find(|s| *s == service)
}

fn push_reason(reason: &str) -> Option<&'static str> {
    ["status", "timeout", "silent", "other"].into_iter().find(|r| *r == reason)
}

fn down(service: &str, reason: &str, browsers: i64) -> Option<Record> {
    let (service, reason) = (push_service(service)?, push_reason(reason)?);
    (1..=3).contains(&browsers).then(|| Record::from(event::push::service_down { service, reason, browsers }))
}

fn recovered(service: &str, failed: i64) -> Option<Record> {
    let service = push_service(service)?;
    (failed > 0).then(|| Record::from(event::push::works_again { service, failed }))
}

fn push(workspace: i64, service: &str, reason: &str, status: Option<i64>) -> Option<Record> {
    if !(1..=9_007_199_254_740_991).contains(&workspace) || status.is_some_and(|s| !(100..=599).contains(&s)) {
        return None;
    }
    let (service, reason) = (push_service(service)?, push_reason(reason)?);
    Some(event::push::failed { workspace, service: Some(service), reason, status, cause: None }.into())
}

fn dropped(workspace: i64, pushes: i64) -> Option<Record> {
    ((1..=9_007_199_254_740_991).contains(&workspace) && (1..=i64::from(u32::MAX)).contains(&pushes))
        .then(|| Record::from(event::push::dropped { workspace, pushes }))
}

pub enum PushWarning {
    Failed(event::push::failed),
    Dropped(event::push::dropped),
    Down(event::push::service_down),
    Recovered(event::push::works_again),
}

impl PushWarning {
    pub(crate) fn observation(
        self,
        now: Time,
        levels: Levels,
    ) -> Option<(Saved, &'static Row, String, Option<String>)> {
        let (saved, record) = match self {
            Self::Failed(event::push::failed { workspace, service, reason, status, .. }) => {
                let service = service?;
                let saved = Saved::Push { workspace, service: service.into(), reason: reason.into(), status };
                (saved, push(workspace, service, reason, status)?)
            }
            Self::Dropped(event::push::dropped { workspace, pushes }) => {
                (Saved::Dropped { workspace, pushes }, dropped(workspace, pushes)?)
            }
            Self::Down(event::push::service_down { service, reason, browsers }) => {
                let saved = Saved::Down { service: service.into(), reason: reason.into(), browsers };
                (saved, down(service, reason, browsers)?)
            }
            Self::Recovered(event::push::works_again { service, failed }) => {
                (Saved::Recovered { service: service.into(), failed }, recovered(service, failed)?)
            }
        };
        let key = record.row.key(&record.fields);
        Some((saved, record.row, key, record.json(now, levels, |_| {})))
    }
}

fn lost(workspace: i64, webhook: i64, events: Option<i64>) -> Option<Record> {
    let valid = |id| (1..=9_007_199_254_740_991).contains(&id);
    (valid(workspace) && valid(webhook) && events.is_none_or(valid))
        .then(|| Record::from(event::hook::lost { workspace, webhook, events }))
}

impl event::hook::lost {
    pub(crate) fn observation(
        self,
        now: Time,
        levels: Levels,
    ) -> Option<(Saved, &'static Row, String, Option<String>)> {
        let Self { workspace, webhook, events } = self;
        let record = lost(workspace, webhook, events)?;
        let key = record.row.key(&record.fields);
        Some((Saved::Lost { workspace, webhook, events }, record.row, key, record.json(now, levels, |_| {})))
    }
}

pub(crate) const APP: &Row = &event::app::failed::ROW;

pub(crate) const DIAGNOSTICS: &[&Row] = &[
    APP,
    &event::http::failed::ROW,
    &event::http::unavailable::ROW,
    &event::http::slow::ROW,
    &event::db::not_noted::ROW,
    &event::auth::provider_failed::ROW,
    &event::auth::guessing::ROW,
    &event::http::limited::ROW,
    &event::push::failed::ROW,
    &event::push::dropped::ROW,
    &event::push::service_down::ROW,
    &event::hook::lost::ROW,
    &event::hook::failed::ROW,
    &event::hook::busy::ROW,
    &event::hook::stopped::ROW,
];

pub(crate) fn diagnostic(name: &str) -> Option<&'static Row> {
    DIAGNOSTICS.iter().copied().find(|row| row.event == name)
}

pub(crate) fn repeat(name: &str) -> Option<&'static Row> {
    if name == event::push::works_again::ROW.event {
        return Some(&event::push::works_again::ROW);
    }
    if name == event::auth::not_signed_in::ROW.event {
        return Some(&event::auth::not_signed_in::ROW);
    }
    if name == event::auth::bad_key::ROW.event {
        return Some(&event::auth::bad_key::ROW);
    }
    for row in [&event::hook::refused::ROW, &event::hook::works_again::ROW] {
        if name == row.event {
            return Some(row);
        }
    }
    diagnostic(name)
}

pub(crate) fn counted(
    row: &Row,
    saved: Option<Saved>,
    assets: &[&'static str],
    count: u64,
    since: Time,
    now: Time,
) -> Option<String> {
    let (name, mut fields) = match saved {
        None => ("others", String::new()),
        Some(saved) if !row.each => ("count", row.shared(&saved.record(row, assets)?.fields, true)),
        Some(_) => return None,
    };
    line::counted(&mut fields, true, name, count, stamp(since));
    let mut json = String::new();
    line::json(&mut json, stamp(now), row, &fields).ok()?;
    Some(json)
}

impl event::app::failed {
    fn record(self) -> Record {
        let mut record = Record::from(self);
        record.fields.push(("op", "client.report".into()));
        record
    }

    pub fn report(self, now: Time, levels: Levels, account: i64, number: Number) -> Report {
        let saved = Browser {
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
        #[cfg(feature = "worker-checks")]
        let shared = record.row.shared(&record.fields, true);
        #[cfg(feature = "worker-checks")]
        let problem = line::problem(&record.fields);
        let line = record.json(now, levels, |fields| {
            line::put(fields, true, "via", &via(AskedHow::Web).into());
            line::put(fields, true, "account", &account.into());
            line::put(fields, true, "request", &number.into());
        });
        Report {
            key,
            #[cfg(feature = "worker-checks")]
            shared,
            #[cfg(feature = "worker-checks")]
            problem,
            line,
            saved: Saved::Browser(saved),
        }
    }
}
