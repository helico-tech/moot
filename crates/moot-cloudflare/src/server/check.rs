//! The private check releases both object gates while it lists remote bytes. The continuation
//! never crosses an RPC boundary and owns the original identity, not the request body.
use std::{future::poll_fn, task::Poll};

use moot_api::WorkspaceCheck;

use super::*;
use crate::delivery::{Health, Sample};

pub(super) struct Plan {
    me: SignedIn,
    cookie: Option<String>,
    site: String,
    keys: Vec<(Key, bool)>,
}

fn recheck(tx: &store::Transaction, me: &SignedIn) -> store::Result<()> {
    let now = Clock.now();
    directory::still_admin(tx, me, now)?;
    // The session could have rotated, or a restored account could now have the old id.
    let current = match &me.with {
        With::Session(_) => store::session(tx, &me.hash, now)?,
        With::Token(_) => store::account_of_token(tx, None, &me.hash, now)?,
    };
    if !current.is_some_and(|one| {
        one.id == me.id
            && one.uid == me.uid
            && one.session_id() == me.session_id()
            && one.token().map(|t| t.id) == me.token().map(|t| t.id)
    }) {
        return Err(identity::sign_in_first().into());
    }
    Ok(())
}

/// The account poll stays under the Server gate and uses its one ordinary handoff deadline.
/// An unavailable observation cannot cancel a known warning or certify a healthy server.
pub(super) struct Warning {
    wrong: bool,
    complete: bool,
    down: store::push_queue::Down,
}

impl Warning {
    pub(super) fn needed(&self) -> Option<store::push_queue::Down> {
        (!self.wrong).then_some(self.down)
    }

    pub(super) fn add(&mut self, warning: Option<bool>) {
        self.wrong |= warning == Some(true);
        self.complete &= warning.is_some();
    }
}

#[wasm_bindgen]
impl Database {
    /// The entry gets success or a fixed step for its log, never the directory or admin report.
    pub fn probe_health(&self, binding: Function) -> Promise {
        let server = Server::new(self, binding);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            Ok(match server.probe_health().await {
                Ok(()) => JsValue::TRUE,
                Err(step) => step.into(),
            })
        })
    }
}

impl Server {
    async fn probe_health(&self) -> std::result::Result<(), &'static str> {
        self.db.write(|tx, _| store::probe_write(tx), |_| {}).map_err(|_| "server_write")?;
        let keys = self
            .db
            .read(|tx| {
                // shortcut: check only Server above ten open workspaces, until there is a bounded background check
                if store::open_workspaces(tx)? > 10 { Ok(None) } else { lifecycle::open_check_keys(tx).map(Some) }
            })
            .map_err(|_| "directory")?;
        let Some(keys) = keys else { return Ok(()) };
        for key in &keys {
            if self.call::<Key>(key, Command::Health).await.map_err(|_| "workspace_probe")? != *key {
                return Err("workspace_probe");
            }
        }
        if self.db.read(lifecycle::open_check_keys).map_err(|_| "directory")? != keys {
            return Err("directory");
        }
        Ok(())
    }

    pub(super) fn account_warning(&self) -> Option<Warning> {
        let check = self.log.as_ref()?;
        let run = check.run.as_ref()?;
        let measure = check.measure.as_ref()?;
        let mut warning = Warning { wrong: false, complete: true, down: Default::default() };
        if self.access.provider.is_some() {
            warning.add(provider_log::Counts::read(run, measure).ok().map(|counts| counts.failing()));
        }
        if !warning.wrong {
            match crate::delivery::PushTotals::measured(run, measure) {
                Ok(totals) => {
                    let down = totals.push_fails();
                    warning.down =
                        moot_server::push_protocol::SERVICES.map(|s| down.contains(s.trim_start_matches('.')));
                }
                Err(_) => warning.add(None),
            }
        }
        Some(warning)
    }

    pub(super) async fn finish_warning(&self, me: &SignedIn, members: &[Key], mut warning: Warning) -> Option<bool> {
        self.db.read(|tx| recheck(tx, me)).ok()?;
        if let Some(down) = warning.needed() {
            let keys = self.db.read(lifecycle::open_check_keys).ok()?;
            for key in keys.iter().filter(|key| !members.contains(key)) {
                let result = self.call::<bool>(key, Command::DeliveryWarning(down)).await;
                self.db
                    .read(|tx| {
                        recheck(tx, me)?;
                        lifecycle::check_current(tx, key, false)
                    })
                    .ok()?;
                warning.add(result.ok());
                if warning.wrong {
                    break;
                }
            }
        }
        (warning.wrong || warning.complete).then_some(warning.wrong)
    }

    fn check_step<T>(&self, step: &'static str, result: Result<T>) -> Result<T> {
        if let Err(error) = &result
            && error.code == ErrorCode::Unavailable
            && let Some(check) = &self.log
        {
            let event = moot_server::log::event::server::check_failed { step, request: check.number };
            if let Some(line) = event.line(Clock.now(), check.base.levels) {
                let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
            }
        }
        result
    }

    pub(super) async fn check(&self, me: &SignedIn, request: &Request) -> Result<Admitted> {
        let check = self.log.as_ref().ok_or_else(unavailable)?;
        self.check_step("log_run", check.run.as_ref().ok_or_else(unavailable))?;
        let keys = self.db.read(|tx| {
            directory::still_admin(tx, me, Clock.now())?;
            lifecycle::check_keys(tx)
        });
        let keys = self.check_step("directory", keys.map_err(check_error))?;
        let server = self.check_size(check)?;
        if keys.is_empty() {
            return self.check_step("report", self.report(server, Vec::new(), Health::default())).map(Admitted::Done);
        }
        for batch in keys.chunks(check_width(keys.len())) {
            self.check_databases(me, batch, None).await?;
        }
        // Keep only the authenticated session cookie in this private, one-shot continuation.
        let cookie = if me.session_id().is_some() { request.session()?.map(str::to_owned) } else { None };
        Ok(Admitted::Files(Box::new(Plan { me: me.clone(), cookie, site: request.site.clone(), keys })))
    }

    async fn check_databases(&self, me: &SignedIn, keys: &[(Key, bool)], run: Option<i64>) -> Result<Vec<Sample>> {
        let mut batch: Vec<_> =
            keys.iter().map(|(key, closed)| (Box::pin(self.check_database(me, key, *closed, run)), None)).collect();
        // Drain the wave even on failure. No Wasm continuation can escape the Server turn.
        poll_fn(|cx| {
            for (call, result) in &mut batch {
                if result.is_none()
                    && let Poll::Ready(value) = call.as_mut().poll(cx)
                {
                    *result = Some(value);
                }
            }
            if batch.iter().all(|(_, result)| result.is_some()) { Poll::Ready(()) } else { Poll::Pending }
        })
        .await;
        batch.into_iter().map(|(_, result)| result.ok_or_else(unavailable)?).collect()
    }

    async fn check_database(&self, me: &SignedIn, key: &Key, closed: bool, run: Option<i64>) -> Result<Sample> {
        let size = self.call::<Sample>(key, Command::CheckDatabase { closed, run }).await;
        let current = self.db.read(|tx| {
            recheck(tx, me)?;
            lifecycle::check_current(tx, key, closed)
        });
        self.check_step("directory", current.map_err(check_error))?;
        let size = size.and_then(|sample| {
            if (1..=9_007_199_254_740_991).contains(&sample.size) { Ok(sample) } else { Err(unavailable()) }
        });
        self.check_step("workspace_probe", size.map_err(|_| unavailable()))
    }

    fn check_size(&self, check: &CheckLog) -> Result<u64> {
        let size = check.measure.as_ref().ok_or_else(unavailable).and_then(crate::database_size);
        self.check_step("server_size", size)
    }

    fn report(&self, server: u64, workspaces: Vec<WorkspaceCheck>, health: Health) -> Result<Value> {
        let check = self.log.as_ref().ok_or_else(unavailable)?;
        let run = check.run.as_ref().ok_or_else(unavailable)?;
        let connected = check
            .measure
            .as_ref()
            .ok_or_else(unavailable)?
            .call1(&JsValue::UNDEFINED, &"connected".into())
            .map_err(|_| unavailable())?;
        if !js_sys::Number::is_safe_integer(&connected) {
            return Err(unavailable());
        }
        let connected = connected.as_f64().filter(|n| *n >= 0.0).ok_or_else(unavailable)? as u64;
        let mut wrong = Vec::new();
        let provider = if self.access.provider.is_some() {
            let counts = provider_log::Counts::read(run, check.measure.as_ref().ok_or_else(unavailable)?)?;
            if counts.failing() {
                wrong.push(moot_api::Wrong {
                    what: "provider_fails".into(),
                    message: "Sign-ins are failing. Look for auth.provider_failed in the log.".into(),
                });
            }
            Some(counts.provider)
        } else {
            None
        };
        let (pushes, webhooks) = health.finish(run, check.measure.as_ref().ok_or_else(unavailable)?, &mut wrong)?;
        let mut result = moot_api::ServerCheck {
            report: String::new(),
            version: moot_server::VERSION.into(),
            started_at: run.started_at,
            connected,
            disk: moot_api::DiskCheck { free: None, server, log: 0, copies: 0, before: 0, backups: 0 },
            workspaces,
            pushes,
            webhooks,
            provider,
            settings: moot_api::ServerSettings { file: None, settings: check.sources.clone() },
            wrong,
            log: run.show(check.base, Clock.now()),
        };
        result.report = moot_server::check_text(&result);
        json(result)
    }
}

// Small reports stop on the first failure. Large ones spend at most four connections per wave.
fn check_width(count: usize) -> usize {
    if count <= 4 { 1 } else { 4 }
}

#[wasm_bindgen]
pub struct CheckFiles {
    server: Server,
    plan: Plan,
}

impl CheckFiles {
    pub(super) fn new(server: Server, plan: Plan) -> Self {
        Self { server, plan }
    }

    async fn complete(&mut self, sizes: &str, version: Option<[u8; 32]>) -> Result<Value> {
        let Self { server, plan } = self;
        let refreshed =
            server.log.as_mut().and_then(|check| check.run.as_mut()).ok_or_else(unavailable).and_then(|run| {
                run.refresh(&server.db, version, Clock.now()).map_err(|_| unavailable())?;
                Ok(run.http_context().generation)
            });
        let generation = match server.check_step("log_run", refreshed) {
            Ok(generation) => generation,
            Err(error) => {
                server.log = None; // Do not forward wishes or an observation from a stale run.
                return Err(error);
            }
        };
        let current = server.db.read(|tx| {
            recheck(tx, &plan.me)?;
            if lifecycle::check_keys(tx)? != plan.keys {
                return Err(store::Error::Value);
            }
            Ok(())
        });
        server.check_step("directory", current.map_err(check_error))?;
        let sizes = serde_json::from_str::<Vec<u64>>(sizes)
            .ok()
            .filter(|sizes| sizes.len() == plan.keys.len() && sizes.iter().all(|&n| n <= 9_007_199_254_740_991));
        let sizes = server.check_step("uploaded_bytes", sizes.ok_or_else(unavailable))?;
        let check = server.log.as_ref().ok_or_else(unavailable)?;
        let bytes = server.check_size(check)?;
        let sampled = Clock.now();
        let mut workspaces = Vec::new();
        let mut health = Health::default();
        let mut sizes = sizes.into_iter();
        for batch in plan.keys.chunks(check_width(plan.keys.len())) {
            let samples = server.check_databases(&plan.me, batch, Some(generation)).await?;
            for (((key, _), sample), files) in batch.iter().zip(samples).zip(sizes.by_ref()) {
                let database = sample.size;
                health.add(sample);
                let run = server.log.as_ref().and_then(|check| check.run.as_ref()).ok_or_else(unavailable)?;
                let highs = server.db.read(|tx| run.timings(tx, key.id, sampled));
                let highs = server.check_step("timings", highs.map_err(check_error))?;
                workspaces.push(WorkspaceCheck {
                    id: key.id,
                    database,
                    wal: 0, // No separate WAL file on this host.
                    files,
                    slowest_op: highs.as_ref().map(|one| one.slowest_op.into()),
                    slowest_ms: highs.as_ref().map_or(0, |one| one.slowest_ms),
                    longest_wait_ms: highs.map_or(0, |one| one.longest_wait_ms),
                });
            }
        }
        server.check_step("report", server.report(bytes, workspaces, health))
    }
}

#[wasm_bindgen]
impl CheckFiles {
    pub fn prefixes(&self) -> std::result::Result<String, JsValue> {
        #[derive(Serialize)]
        struct Prefix<'a> {
            id: i64,
            stamp: &'a str,
        }
        let prefixes: Vec<_> = self.plan.keys.iter().map(|(key, _)| Prefix { id: key.id, stamp: &key.stamp }).collect();
        serde_json::to_string(&prefixes).map_err(|_| JsValue::UNDEFINED)
    }

    pub fn finish(mut self, sizes: String, env: &JsValue) -> Promise {
        let version = deployment(env);
        future_to_promise(async move {
            let result =
                self.complete(&sizes, version).await.map_err(|e| identity::way_in(e, Some(self.plan.site), None));
            // A failed measurement still used the credential. Only success guarantees we
            // rechecked it after the last await; a failure can itself be a lost credential.
            if result.is_ok() || self.server.db.read(|tx| recheck(tx, &self.plan.me)).is_ok() {
                let asks = Asks { account: Some(self.plan.me), caller: None };
                self.server.note_use(&asks, "server.check", self.plan.cookie.as_deref());
            }
            self.server.reply(result)
        })
    }
}
