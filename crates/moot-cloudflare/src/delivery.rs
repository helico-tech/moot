//! Private delivery observations: aggregates, bounded endpoint digests and typed webhook events.
use std::collections::{BTreeMap, BTreeSet};

use crate::{Database, server::deployment};
use js_sys::Function;
use moot_api::{ApiError, PushCheck, PushSkipped, Time, WebhookCheck, Wrong};
use moot_server::Clock;
use moot_server::{
    log::{WebhookAnswer, WebhookEvent},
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

#[wasm_bindgen]
impl Database {
    /// A generation is never reused, even on a rollback to an older version.
    pub fn delivery_run(&self, env: &JsValue) -> Option<f64> {
        let run = self.0.log_run(Some(deployment(env)?), Clock.now()).ok()??;
        let generation = run.http_context().generation;
        (1..=9_007_199_254_740_991).contains(&generation).then_some(generation as f64)
    }

    #[cfg(feature = "worker-checks")]
    pub fn check_service(&self, url: &str) -> Option<String> {
        push_protocol::service_of(url).map(str::to_owned)
    }
}

#[derive(Serialize, Deserialize)]
struct Hooks {
    owner: [u8; 32],
    run: i64,
    counts: BTreeMap<i64, (u64, u64)>,
    // Disposable log state only. Neither leases nor retry deadlines read it.
    #[serde(default)]
    streaks: BTreeMap<i64, (i64, Streak)>,
}

#[derive(Serialize, Deserialize)]
enum Streak {
    Stopped,
    Retry { seq: i64, tries: u32 },
}

pub(crate) enum HookOutcome {
    Count(bool),
    Retry { seq: i64, answer: WebhookAnswer, stage: u32 },
    Stopped,
}

impl Hooks {
    fn load(kv: &Function) -> store::Result<Option<Self>> {
        let raw = kv.call2(&JsValue::UNDEFINED, &JsValue::UNDEFINED, &true.into()).map_err(|_| store::Error::Value)?;
        if raw.is_undefined() {
            return Ok(None);
        }
        let saved: Self = serde_json::from_str(&raw.as_string().ok_or(store::Error::Value)?)?;
        if saved.counts.len() > MOST as usize || saved.streaks.keys().any(|id| !saved.counts.contains_key(id)) {
            return Err(store::Error::Value);
        }
        Ok(Some(saved))
    }

    fn read(kv: &Function, owner: [u8; 32], run: i64) -> store::Result<Self> {
        if let Some(saved) = Self::load(kv)?
            && saved.owner == owner
        {
            if saved.run > run {
                return Err(store::Error::Value);
            }
            if saved.run == run {
                return Ok(saved);
            }
        }
        Ok(Self { owner, run, counts: BTreeMap::new(), streaks: BTreeMap::new() })
    }

    fn save(&self, kv: &Function) {
        if let Ok(value) = serde_json::to_string(self) {
            let _ = kv.call2(&JsValue::UNDEFINED, &value.into(), &true.into());
        }
    }
}

impl Database {
    pub(crate) fn forget_hook(&self, kv: &Function, key: &Key, id: i64) {
        if let Ok(Some(mut hooks)) = Hooks::load(kv)
            && hooks.owner == incarnation(key)
            && hooks.counts.remove(&id).is_some()
        {
            hooks.streaks.remove(&id);
            hooks.save(kv);
        }
    }

    /// Statistics cannot change the result of a committed post or ask the sender to repeat it.
    pub(crate) fn note_hook(
        &self,
        kv: &Function,
        key: &Key,
        run: i64,
        id: i64,
        outcome: HookOutcome,
    ) -> Option<WebhookEvent> {
        let mut hooks = Hooks::read(kv, incarnation(key), run).ok()?;
        if hooks.counts.len() >= MOST as usize && !hooks.counts.contains_key(&id) {
            let live = self.0.read(store::webhooks).ok()?;
            hooks.counts.retain(|id, _| live.iter().any(|hook| hook.id == *id));
            hooks.streaks.retain(|id, _| hooks.counts.contains_key(id));
            if hooks.counts.len() >= MOST as usize {
                return None;
            }
        }
        let generation = key.generation;
        let previous = hooks.streaks.remove(&id).filter(|(g, _)| *g == generation).map(|(_, streak)| streak);
        let (yes, no) = hooks.counts.entry(id).or_default();
        let event = match outcome {
            HookOutcome::Stopped => {
                if matches!(previous, Some(Streak::Stopped)) {
                    return None;
                }
                hooks.streaks.insert(id, (generation, Streak::Stopped));
                Some(WebhookEvent::Stopped)
            }
            HookOutcome::Count(sent) => {
                let count = if sent { yes } else { no };
                *count = count.saturating_add(1);
                None
            }
            HookOutcome::Retry { seq, answer, stage } => {
                *no = no.saturating_add(1);
                // The SQL stage stops at the longest delay. Keep counting this event, not earlier skips.
                let before = match previous {
                    Some(Streak::Retry { seq: prev, tries }) if prev == seq && stage > 0 => tries.max(stage),
                    _ => stage,
                };
                let tries = before.saturating_add(1);
                hooks.streaks.insert(id, (generation, Streak::Retry { seq, tries }));
                Some(WebhookEvent::Failed { seq, answer, tries })
            }
        };
        hooks.save(kv);
        event
    }
}

pub(crate) fn report_webhook(
    sink: &Function,
    key: &Key,
    run: i64,
    number: Option<moot_api::Number>,
    webhook: i64,
    events: Vec<WebhookEvent>,
) {
    if events.is_empty() {
        return;
    }
    let debug_only = matches!(events.as_slice(), [WebhookEvent::Sent { .. }]);
    let report = store::WebhookReport { key: key.clone(), run, number, webhook, events };
    if let Ok(json) = serde_json::to_string(&report) {
        let _ = sink.call2(&JsValue::UNDEFINED, &json.into(), &debug_only.into());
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
    result.busy = busy(kv, key, now, result.hooks.iter().map(|hook| hook.id))?;
    Ok(result)
}

fn busy(kv: &Function, key: &Key, now: Time, mut ids: impl Iterator<Item = i64>) -> store::Result<bool> {
    let mut counts = recent(kv, incarnation(key))?;
    Ok(ids.any(|id| {
        counts.get_mut(&id).is_some_and(|minutes| {
            minutes.last_hour(now);
            minutes.in_the_last(10) > 200
        })
    }))
}

/// Neither warning depends on per-run delivery totals, browser subscriptions or the backlog.
pub(crate) fn warning(tx: &Transaction, key: &Key, kv: &Function, now: Time) -> store::Result<bool> {
    let hooks = store::webhook_warnings(tx)?;
    if hooks.iter().any(|(_, failing)| *failing) {
        return Ok(true);
    }
    busy(kv, key, now, hooks.into_iter().map(|(id, _)| id))
}

#[derive(Default)]
pub(crate) struct Health(Sample);

#[derive(Deserialize)]
struct PushTotals {
    run: i64,
    services: BTreeMap<String, Service>,
}

#[derive(Default, Deserialize)]
struct Service {
    sent: u64,
    failed: u64,
    last_sent_at: Option<Time>,
    resting: u64,
    gone: u64,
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
