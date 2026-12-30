//! Private delivery observations: aggregates, bounded endpoint digests and typed webhook events.
use std::collections::{BTreeMap, BTreeSet};

use crate::{Database, server::deployment};
use js_sys::Function;
use moot_api::{ApiError, PushCheck, PushSkipped, Time, WebhookCheck, Wrong};
use moot_server::Clock;
use moot_server::{
    log::{Policy, PushWarning, WebhookAnswer, WebhookEvent, event::push},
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

/// Keep known positives even if another observation failed.
pub(crate) fn warning(
    tx: &Transaction,
    key: &Key,
    kv: &Function,
    now: Time,
    down: store::push_queue::Down,
) -> store::Result<bool> {
    let hooks = webhook_warning(tx, key, kv, now);
    if matches!(hooks, Ok(true)) {
        return Ok(true);
    }
    if store::push_queue::affected(tx, down)? {
        return Ok(true);
    }
    hooks
}

fn webhook_warning(tx: &Transaction, key: &Key, kv: &Function, now: Time) -> store::Result<bool> {
    let hooks = store::webhook_warnings(tx)?;
    if hooks.iter().any(|(_, failing)| *failing) {
        return Ok(true);
    }
    busy(kv, key, now, hooks.into_iter().map(|(id, _)| id))
}

#[derive(Default)]
pub(crate) struct Health(Sample);

const WINDOW: i64 = 10 * 60_000;

fn service(index: usize) -> Option<&'static str> {
    push_protocol::SERVICES.get(index).map(|name| name.trim_start_matches('.'))
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PushTotals {
    run: i64,
    services: BTreeMap<String, Service>,
}

impl PushTotals {
    fn read(run: &store::LogRun, saved: Option<String>) -> Option<Self> {
        let generation = run.http_context().generation;
        if let Some(raw) = saved {
            let totals: Self = serde_json::from_str(&raw).ok()?;
            if totals.run == generation {
                return Some(totals);
            }
        }
        Some(Self { run: generation, services: BTreeMap::new() })
    }

    pub fn measured(run: &store::LogRun, measure: &Function) -> Result<Self, ApiError> {
        let raw = measure.call1(&JsValue::UNDEFINED, &"pushes".into()).map_err(|_| unavailable())?;
        let saved = if raw.is_undefined() { None } else { Some(raw.as_string().ok_or_else(unavailable)?) };
        let totals = Self::read(run, saved).ok_or_else(unavailable)?;
        for service in totals.services.keys() {
            if service != "none" && !push_protocol::SERVICES.iter().any(|name| name.trim_start_matches('.') == service)
            {
                return Err(unavailable());
            }
        }
        Ok(totals)
    }

    /// Account warnings and server.check must intersect these with live subscriptions.
    pub fn push_fails(&self) -> BTreeSet<&'static str> {
        push_protocol::SERVICES
            .into_iter()
            .map(|name| name.trim_start_matches('.'))
            .filter(|name| self.services.get(*name).and_then(|s| s.failures.as_ref()).is_some_and(|f| f.down))
            .collect()
    }

    fn failures(&self) -> impl Iterator<Item = &Failures> {
        self.services.values().filter_map(|s| s.failures.as_ref())
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Service {
    sent: u64,
    failed: u64,
    last_sent_at: Option<Time>,
    resting: u64,
    gone: u64,
    looking: u64,
    deleted: u64,
    signed_out: u64,
    no_subscription: u64,
    too_many: u64,
    failures: Option<Failures>,
}

/// One timer per service, never a polling loop. A failed check is reconsidered
/// only on another failure. Success clears the whole streak, not lifetime totals.
#[derive(Serialize, Deserialize)]
struct Failures {
    due: Option<i64>,
    failed: i64,
    reason: String,
    recent: Vec<([u8; 32], i64)>,
    down: bool,
}

impl Failures {
    fn new(now: i64) -> Self {
        Self { due: Some(now + WINDOW), failed: 0, reason: String::new(), recent: Vec::new(), down: false }
    }

    fn note(&mut self, digest: [u8; 32], reason: &str, now: i64) {
        self.failed = self.failed.saturating_add(1);
        if self.down {
            return;
        }
        self.reason = reason.into();
        self.recent.retain(|(id, _)| *id != digest);
        self.recent.insert(0, (digest, now));
        self.recent.truncate(3);
        // A held response can finish after the timer's deadline but before its alarm.
        // Evaluate at the newest failure instead of combining two disjoint windows.
        self.due = Some(self.due.unwrap_or(now).max(now));
    }

    fn ready(&self, now: i64) -> bool {
        self.due.is_some_and(|at| at <= now)
    }

    // Like the native timer, evaluate the first window at its deadline even if woken late.
    fn recent(&self) -> BTreeSet<[u8; 32]> {
        self.recent
            .iter()
            .filter(|(_, when)| self.due.is_some_and(|at| (0..=WINDOW).contains(&at.saturating_sub(*when))))
            .map(|(id, _)| *id)
            .collect()
    }
}

struct Observer {
    run: store::LogRun,
    base: Policy,
    sink: Function,
}

impl Observer {
    fn new(db: &Database, env: &JsValue, sink: Function) -> Option<Self> {
        let settings = crate::config(env).ok()?;
        let run = db.0.log_run(Some(deployment(env)?), Clock.now()).ok()??;
        let base = Policy { levels: settings.log, slow: settings.log_slow };
        Some(Self { run, base, sink })
    }

    fn emit(&self, db: &store::Store, key: Option<&Key>, event: PushWarning) {
        if let Ok(Some(line)) = db.record_push(&self.run, self.base, key, event, Clock.now()) {
            let _ = self.sink.call1(&JsValue::UNDEFINED, &line.into());
        }
    }
}

/// The receipt remembers a service and a single digest, never the URL or the post.
#[wasm_bindgen]
pub struct PushReceipt {
    service: &'static str,
    digest: Option<[u8; 32]>,
    observer: Observer,
}

#[wasm_bindgen]
impl Database {
    pub fn push_notes(
        &self,
        key: &str,
        notes: &str,
        saved: Option<String>,
        env: &JsValue,
        sink: Function,
    ) -> Option<String> {
        let key: Key = serde_json::from_str(key).ok()?;
        let notes: store::push_queue::Notes = serde_json::from_str(notes).ok()?;
        let observer = Observer::new(self, env, sink)?;
        if self.0.read(|tx| store::lifecycle::delivery_active(tx, &key)).ok()? != Some(true) {
            return None;
        }
        if notes.dropped > 0 {
            let warning = push::dropped { workspace: key.id, pushes: notes.dropped as i64 };
            observer.emit(&self.0, Some(&key), PushWarning::Dropped(warning));
        }
        let mut totals = PushTotals::read(&observer.run, saved)?;
        if notes.no_subscription > 0 || notes.too_many > 0 {
            let none = totals.services.entry("none".into()).or_default();
            none.no_subscription = none.no_subscription.saturating_add(notes.no_subscription);
            none.too_many = none.too_many.saturating_add(notes.too_many as u64);
        }
        for (index, count) in notes.looking.into_iter().enumerate().filter(|(_, count)| *count > 0) {
            let counts = totals.services.entry(service(index)?.into()).or_default();
            counts.looking = counts.looking.saturating_add(count);
        }
        serde_json::to_string(&totals).ok()
    }

    pub fn push_receipt(
        &self,
        index: usize,
        digest: Option<Vec<u8>>,
        env: &JsValue,
        sink: Function,
    ) -> Option<PushReceipt> {
        let observer = Observer::new(self, env, sink)?;
        Some(PushReceipt { service: service(index)?, digest: digest.and_then(|d| d.try_into().ok()), observer })
    }

    pub fn push_review_wake(&self, saved: &str, after: Option<i64>) -> Option<i64> {
        let totals: PushTotals = serde_json::from_str(saved).ok()?;
        totals.failures().filter_map(|one| one.due).filter(|due| after.is_none_or(|at| *due > at)).min()
    }
}

pub(crate) struct PushReview {
    observer: Observer,
    totals: PushTotals,
    now: i64,
}

impl PushReview {
    pub fn new(db: &Database, env: &JsValue, sink: Function, saved: String, now: i64) -> Option<Self> {
        let observer = Observer::new(db, env, sink)?;
        let totals = PushTotals::read(&observer.run, Some(saved))?;
        Some(Self { observer, totals, now })
    }

    pub fn needed(&self) -> store::push_queue::Needed {
        std::array::from_fn(|i| {
            let Some(f) = service(i).and_then(|name| self.totals.services.get(name)).and_then(|s| s.failures.as_ref())
            else {
                return 0;
            };
            match f.recent().len() {
                n @ 1..=2 if f.ready(self.now) => n + 1,
                _ => 0,
            }
        })
    }

    pub fn finish(mut self, db: &store::Store, browsers: Option<store::push_queue::Browsers>) -> Option<String> {
        let run = &mut self.observer.run;
        run.refresh(db, Some(run.http_context().version), Clock.now()).ok()?;
        for index in 0..push_protocol::SERVICES.len() {
            let service = service(index)?;
            let Some(one) = self.totals.services.get_mut(service).and_then(|s| s.failures.as_mut()) else { continue };
            if !one.ready(self.now) {
                continue;
            }
            let recent = one.recent();
            one.due = None;
            if recent.len() < 3
                && !browsers.as_ref().is_some_and(|all| !all[index].is_empty() && all[index].is_subset(&recent))
            {
                continue;
            }
            one.down = true;
            let reason = match one.reason.as_str() {
                "status" => "status",
                "timeout" => "timeout",
                "silent" => "silent",
                _ => "other",
            };
            let warning = push::service_down { service, reason, browsers: recent.len() as i64 };
            self.observer.emit(db, None, PushWarning::Down(warning));
        }
        serde_json::to_string(&self.totals).ok()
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
        let run = &mut self.observer.run;
        run.refresh(&db.0, Some(run.http_context().version), Clock.now()).ok()?;
        if db.0.read(|tx| store::lifecycle::delivery_active(tx, &key)).ok()? != Some(true) {
            return None;
        }
        let mut totals = PushTotals::read(run, saved)?;
        let counts = totals.services.entry(self.service.into()).or_default();
        let count = match result {
            "sent" => {
                counts.last_sent_at = Some(Time(now));
                if let Some(one) = counts.failures.take().filter(|one| one.down) {
                    let event = push::works_again { service: self.service, failed: one.failed };
                    self.observer.emit(&db.0, None, PushWarning::Recovered(event));
                }
                &mut counts.sent
            }
            "gone" => &mut counts.gone,
            "resting" => &mut counts.resting,
            "signed_out" => &mut counts.signed_out,
            "deleted" => &mut counts.deleted,
            "looking" => &mut counts.looking,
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
                self.observer.emit(&db.0, Some(&key), PushWarning::Failed(failure));
                counts.failures.get_or_insert_with(|| Failures::new(now)).note(self.digest?, reason, now);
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
        let snapshot = PushTotals::measured(run, measure)?;
        if snapshot.push_fails().into_iter().any(|name| self.0.browsers.contains_key(name)) {
            wrong.push(Wrong {
                what: "push_fails".into(),
                message: "Pushes are not getting through. Look for push.failed in the log.".into(),
            });
        }
        let mut totals = snapshot.services;
        for service in self.0.browsers.keys() {
            totals.entry(service.clone()).or_default();
        }
        let mut pushes = Vec::new();
        for (service, counts) in totals {
            let browsers = self.0.browsers.get(&service).map_or(0, |seen| seen.len() as u64);
            let skipped = [
                ("deleted", counts.deleted),
                ("gone", counts.gone),
                ("looking", counts.looking),
                ("no_subscription", counts.no_subscription),
                ("resting", counts.resting),
                ("signed_out", counts.signed_out),
                ("too_many", counts.too_many),
            ]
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
