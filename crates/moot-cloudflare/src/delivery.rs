//! Private delivery observations. Only aggregates and bounded endpoint digests leave Workspace.
use std::collections::{BTreeMap, BTreeSet};

use crate::{Database, server::deployment};
use js_sys::Function;
use moot_api::{ApiError, PushCheck, PushSkipped, Time, WebhookCheck, Wrong};
use moot_server::Clock;
use moot_server::{
    log::{Policy, PushWarning, event::push},
    push_protocol, secrets,
    store::{self, Transaction, lifecycle::Key},
    webhooks::MOST,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::{
    server::unavailable,
    webhooks::{incarnation, recent},
};

#[cfg(feature = "worker-checks")]
#[wasm_bindgen]
impl Database {
    /// A generation is never reused, even on a rollback to an older version.
    pub fn delivery_run(&self, env: &JsValue) -> Option<f64> {
        let run = self.0.log_run(Some(deployment(env)?), Clock.now()).ok()??;
        let generation = run.http_context().generation;
        (1..=9_007_199_254_740_991).contains(&generation).then_some(generation as f64)
    }
}

#[derive(Serialize, Deserialize)]
struct Hooks {
    owner: [u8; 32],
    run: i64,
    counts: BTreeMap<i64, (u64, u64)>,
}

impl Hooks {
    fn read(kv: &Function, owner: [u8; 32], run: i64) -> store::Result<Self> {
        let raw = kv.call2(&JsValue::UNDEFINED, &JsValue::UNDEFINED, &true.into()).map_err(|_| store::Error::Value)?;
        if !raw.is_undefined() {
            let saved: Self = serde_json::from_str(&raw.as_string().ok_or(store::Error::Value)?)?;
            if saved.owner == owner {
                if saved.counts.len() > MOST as usize || saved.run > run {
                    return Err(store::Error::Value);
                }
                if saved.run == run {
                    return Ok(saved);
                }
            }
        }
        Ok(Self { owner, run, counts: BTreeMap::new() })
    }
}

#[cfg(feature = "worker-checks")]
impl Database {
    /// Statistics cannot change the result of a committed post or ask the sender to repeat it.
    pub(crate) fn note_hook(&self, kv: &Function, owner: [u8; 32], run: i64, id: i64, sent: bool) {
        let Ok(mut hooks) = Hooks::read(kv, owner, run) else { return };
        if hooks.counts.len() >= MOST as usize && !hooks.counts.contains_key(&id) {
            let Ok(live) = self.0.read(store::webhooks) else { return };
            hooks.counts.retain(|id, _| live.iter().any(|hook| hook.id == *id));
            if hooks.counts.len() >= MOST as usize {
                return;
            }
        }
        let (yes, no) = hooks.counts.entry(id).or_default();
        let count = if sent { yes } else { no };
        *count = count.saturating_add(1);
        if let Ok(value) = serde_json::to_string(&hooks) {
            let _ = kv.call2(&JsValue::UNDEFINED, &value.into(), &true.into());
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Sample {
    pub size: u64,
    browsers: BTreeMap<String, BTreeSet<[u8; 32]>>,
    hooks: Vec<WebhookCheck>,
    failing: bool,
    busy: bool,
}

pub(crate) fn sample(
    tx: &Transaction,
    key: &Key,
    size: u64,
    kv: &Function,
    run: Option<i64>,
    now: Time,
) -> store::Result<Sample> {
    let mut result = Sample { size, ..Sample::default() };
    let Some(run) = run else { return Ok(result) };
    // Never return a partial browser count, or materialize an unlimited RPC response.
    for endpoint in store::checked_browsers(tx)? {
        if let Some(service) = push_protocol::service_of(&endpoint) {
            result.browsers.entry(service.into()).or_default().insert(secrets::hash(&endpoint));
        }
    }
    let hooks = Hooks::read(kv, incarnation(key), run)?;
    for hook in store::webhook_queues(tx)? {
        let (sent, failed) = hooks.counts.get(&hook.id).copied().unwrap_or_default();
        result.failing |= hook.failing;
        result.hooks.push(WebhookCheck { workspace_id: key.id, id: hook.id, sent, failed, waiting: hook.waiting });
    }
    let mut counts = recent(kv, incarnation(key))?;
    for hook in &result.hooks {
        if let Some(minutes) = counts.get_mut(&hook.id) {
            minutes.last_hour(now);
            result.busy |= minutes.in_the_last(10) > 200;
        }
    }
    Ok(result)
}

#[derive(Default)]
pub(crate) struct Health(Sample);

#[derive(Serialize, Deserialize)]
struct PushTotals {
    run: i64,
    services: BTreeMap<String, Service>,
}

#[derive(Default, Serialize, Deserialize)]
struct Service {
    sent: u64,
    failed: u64,
    last_sent_at: Option<Time>,
    resting: u64,
    gone: u64,
}

/// Only the allowlisted service and the committed Server run cross the Fetch wait.
#[wasm_bindgen]
pub struct PushReceipt {
    service: &'static str,
    run: store::LogRun,
    base: Policy,
    sink: Function,
}

#[wasm_bindgen]
impl Database {
    pub fn record_dropped(&self, key: &str, pushes: u32, env: &JsValue, sink: Function) -> Option<bool> {
        let key: Key = serde_json::from_str(key).ok()?;
        let settings = crate::config(env).ok()?;
        let now = Clock.now();
        let run = self.0.log_run(Some(deployment(env)?), now).ok()??;
        let base = Policy { levels: settings.log, slow: settings.log_slow };
        let warning = PushWarning::Dropped(push::dropped { workspace: key.id, pushes: i64::from(pushes) });
        if let Some(line) = self.0.record_push(&run, base, &key, warning, now).ok()? {
            let _ = sink.call1(&JsValue::UNDEFINED, &line.into());
        }
        Some(true)
    }

    pub fn push_receipt(&self, url: &str, env: &JsValue, sink: Function) -> Option<PushReceipt> {
        let service = push_protocol::service_of(url)?;
        let settings = crate::config(env).ok()?;
        let run = self.0.log_run(Some(deployment(env)?), Clock.now()).ok()??;
        let base = Policy { levels: settings.log, slow: settings.log_slow };
        Some(PushReceipt { service, run, base, sink })
    }
}

#[wasm_bindgen]
impl PushReceipt {
    pub fn finish(
        &mut self,
        db: &Database,
        key: &str,
        result: &str,
        status: Option<u16>,
        saved: Option<String>,
        now: i64,
    ) -> Option<String> {
        let key: Key = serde_json::from_str(key).ok()?;
        let current = self.run.http_context();
        let at = Clock.now();
        self.run.refresh(&db.0, Some(current.version), at).ok()?;
        if db.0.read(|tx| store::lifecycle::delivery_active(tx, &key)).ok()? != Some(true) {
            return None;
        }
        let run = current.generation;
        let mut totals: PushTotals = match saved {
            Some(value) => serde_json::from_str(&value).ok()?,
            None => PushTotals { run, services: BTreeMap::new() },
        };
        if totals.run != run {
            totals = PushTotals { run, services: BTreeMap::new() };
        }
        let counts = totals.services.entry(self.service.into()).or_default();
        let count = match result {
            "sent" => {
                counts.last_sent_at = Some(Time(now));
                &mut counts.sent
            }
            "gone" => &mut counts.gone,
            "resting" => &mut counts.resting,
            "failed" | "silent" | "timeout" => {
                let reason = match result {
                    "silent" => "silent",
                    "timeout" => "timeout",
                    _ if status.is_some() => "status",
                    _ => "other",
                };
                let failure = push::failed {
                    workspace: key.id,
                    service: Some(self.service),
                    reason,
                    status: status.map(i64::from),
                    cause: None,
                };
                if let Ok(Some(line)) = db.0.record_push(&self.run, self.base, &key, PushWarning::Failed(failure), at) {
                    let _ = self.sink.call1(&JsValue::UNDEFINED, &line.into());
                }
                &mut counts.failed
            }
            _ => return None,
        };
        *count = count.saturating_add(1);
        serde_json::to_string(&totals).ok()
    }
}

impl Health {
    pub fn add(&mut self, sample: Sample) {
        self.0.failing |= sample.failing;
        self.0.busy |= sample.busy;
        self.0.hooks.extend(sample.hooks);
        for (service, browsers) in sample.browsers {
            self.0.browsers.entry(service).or_default().extend(browsers);
        }
    }

    pub fn finish(
        self,
        run: &store::LogRun,
        measure: &Function,
        wrong: &mut Vec<Wrong>,
    ) -> Result<(Vec<PushCheck>, Vec<WebhookCheck>), ApiError> {
        let raw = measure.call1(&JsValue::UNDEFINED, &"pushes".into()).map_err(|_| unavailable())?;
        let mut totals = BTreeMap::new();
        if !raw.is_undefined() {
            let saved: PushTotals =
                serde_json::from_str(&raw.as_string().ok_or_else(unavailable)?).map_err(|_| unavailable())?;
            if saved.run == run.http_context().generation {
                totals = saved.services;
            }
        }
        for service in self.0.browsers.keys() {
            totals.entry(service.clone()).or_default();
        }
        let mut pushes = Vec::new();
        for (service, counts) in totals {
            if !push_protocol::SERVICES.iter().any(|name| name.trim_start_matches('.') == service) {
                return Err(unavailable());
            }
            let browsers = self.0.browsers.get(&service).map_or(0, |seen| seen.len() as u64);
            let skipped = [("gone", counts.gone), ("resting", counts.resting)]
                .into_iter()
                .filter(|(_, n)| *n > 0)
                .map(|(reason, count)| PushSkipped { reason: reason.into(), count })
                .collect();
            pushes.push(PushCheck {
                service,
                sent: counts.sent,
                failed: counts.failed,
                skipped,
                last_sent_at: counts.last_sent_at,
                browsers,
            });
        }
        if self.0.failing {
            wrong.push(Wrong {
                what: "webhook_fails".into(),
                message: "A webhook failed. Check the receiver and look for hook.failed in the log.".into(),
            });
        }
        if self.0.busy {
            wrong.push(Wrong {
                what: "webhook_busy".into(),
                message: "A webhook is very busy. Check whether two bots are answering each other.".into(),
            });
        }
        Ok((pushes, self.0.hooks))
    }
}
