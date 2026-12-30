//! One Workspace alarm. SQLite owns delivery and failures; the small scheduling hints can be lost.
use std::collections::BTreeMap;

use js_sys::Function;
use moot_api::Time;
use moot_server::counts::Minutes;
use moot_server::secrets;
use moot_server::store::{self, Delivery, Due, Kind, PendingHook, Transaction, Uid, lifecycle};
use moot_server::webhook_protocol::{self, KEPT, RETRY_SECONDS};
use moot_server::webhooks::MOST;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::Database;

const BATCH: usize = 4;
const LEASE_MS: i64 = 30_000;

#[derive(Serialize, Deserialize, Default)]
struct Schedule {
    owner: [u8; 32],
    after: i64,
    #[serde(default)]
    suspended: bool,
    leases: BTreeMap<i64, Lease>,
}

#[derive(Serialize, Deserialize)]
struct Lease {
    pending: PendingHook,
    token: Uid,
    until: Time,
}

#[derive(Serialize, Deserialize)]
struct Claim {
    // Opaque through JavaScript. Only the directory key crosses to Server.
    key: String,
    id: i64,
    token: Uid,
}

#[derive(Serialize, Default)]
struct Plan {
    more: bool,
    schedule: Schedule,
    claims: Vec<Claim>,
    cancel: Vec<i64>,
    wake: Option<Time>,
}

fn owner(key: &lifecycle::Key) -> store::Result<[u8; 32]> {
    Ok(secrets::hash(&serde_json::to_string(key)?))
}

/// Counts survive a soft close and restore. Only delivery leases depend on the generation.
pub(super) fn incarnation(key: &lifecycle::Key) -> [u8; 32] {
    secrets::hash(&key.stamp)
}

/// A separate KV entry: losing scheduling hints must not also lose the last hour.
#[derive(Serialize, Deserialize)]
struct Arrivals {
    owner: [u8; 32],
    hooks: BTreeMap<i64, Minutes>,
}

#[cfg(feature = "worker-checks")]
pub(super) fn recent(kv: &Function, owner: [u8; 32]) -> store::Result<BTreeMap<i64, Minutes>> {
    let value = kv.call0(&JsValue::UNDEFINED).map_err(|_| store::Error::Value)?;
    if value.is_undefined() {
        return Ok(BTreeMap::new());
    }
    let saved: Arrivals = serde_json::from_str(&value.as_string().ok_or(store::Error::Value)?)?;
    if saved.hooks.len() > MOST as usize {
        return Err(store::Error::Value);
    }
    Ok(if saved.owner == owner { saved.hooks } else { BTreeMap::new() })
}

/// Only after a successful SQL turn. A failed statistics read or write must never replay a delivery.
pub(super) fn arrivals(kv: &Function, owner: [u8; 32], update: impl FnOnce(&mut BTreeMap<i64, Minutes>)) {
    let Ok(value) = kv.call0(&JsValue::UNDEFINED) else { return };
    let saved = value.as_string().unwrap_or_default();
    let mut counts = serde_json::from_str::<Arrivals>(&saved)
        .ok()
        .filter(|counts| counts.owner == owner && counts.hooks.len() <= MOST as usize)
        .unwrap_or_else(|| Arrivals { owner, hooks: BTreeMap::new() });
    update(&mut counts.hooks);
    let next = if counts.hooks.is_empty() {
        String::new()
    } else {
        let Ok(next) = serde_json::to_string(&counts) else { return };
        next
    };
    if next != saved {
        let _ = kv.call1(&JsValue::UNDEFINED, &next.into());
    }
}

fn retry_at(pending: &PendingHook) -> Option<Time> {
    if !pending.reset
        && pending.retry_seq.is_some()
        && let Some(at) = pending.failed_at
        && pending.retry_stage > 0
    {
        let delay = RETRY_SECONDS[(pending.retry_stage as usize - 1).min(RETRY_SECONDS.len() - 1)] as i64 * 1000;
        return Some(Time(at.0.saturating_add(delay)));
    }
    None
}

fn plan(
    tx: &Transaction,
    saved: &str,
    now: Time,
    claim: bool,
    active: &[i64],
    rejected: Option<Claim>,
) -> store::Result<Plan> {
    let Some(key) = lifecycle::active_key(tx)? else { return Ok(Plan::default()) };
    let owner = owner(&key)?;
    let mut previous = serde_json::from_str::<Schedule>(saved).unwrap_or_default();
    if previous.owner != owner {
        previous = Schedule::default();
    }
    // Only a live lease for this owner can suspend it. A delayed result must
    // never suppress the next generation or a replacement lease.
    let suspended = previous.suspended
        || rejected.is_some_and(|claim| {
            previous.leases.get(&claim.id).is_some_and(|lease| lease.token == claim.token && lease.until > now)
        });
    let schedule = Schedule { owner, after: previous.after, suspended, leases: BTreeMap::new() };
    if suspended {
        return Ok(Plan { schedule, ..Plan::default() });
    }
    let (mut hooks, more) = store::webhook_heads(tx, claim)?;
    let mut plan = Plan { more, schedule, ..Plan::default() };
    // Only committed state can cancel a delivery, never the id in a request or a missing lease.
    plan.cancel.extend(active.iter().filter(|&&id| !hooks.iter().any(|hook| hook.id == id)));
    hooks.sort_by_key(|h| (h.id <= previous.after, h.id));
    let recovery = Time(now.0 + LEASE_MS);
    for pending in hooks {
        let retry = retry_at(&pending);
        if pending.seq.is_none() && !pending.reset {
            // A private page may expose this hook's retry. Keep its deadline, but
            // never claim the event until the next scan verifies the head.
            if more && let Some(at) = retry.filter(|at| *at > now) {
                plan.wake = Some(plan.wake.map_or(at, |wake| wake.min(at)));
            }
            continue;
        }
        let id = pending.id;
        let mut due = retry.filter(|_| pending.seq == pending.retry_seq).unwrap_or(now);
        if let Some(mut lease) = previous.leases.remove(&id)
            && lease.pending.same_head(&pending)
            && lease.until > now
            && lease.until <= recovery
        {
            due = due.max(lease.until);
            lease.pending = pending;
            plan.schedule.leases.insert(id, lease);
        } else if active.contains(&id) || active.len() + plan.claims.len() >= BATCH {
            // Live sends outlast missing hints. Each completion replans as it frees a slot.
            due = due.max(recovery);
        } else if due <= now {
            due = now;
            if claim {
                let token = secrets::uid()?;
                due = recovery;
                plan.schedule.leases.insert(id, Lease { pending, token, until: due });
                plan.claims.push(Claim { key: serde_json::to_string(&key)?, id, token });
                plan.schedule.after = id;
            }
        }
        plan.wake = Some(plan.wake.map_or(due, |at| at.min(due)));
    }
    Ok(plan)
}

// A lease never grants authority. Recheck the object and SQL head before posting and again on return.
fn current(tx: &Transaction, schedule: &Schedule, claim: &Claim, now: Time) -> store::Result<Option<lifecycle::Key>> {
    let Some(key) = lifecycle::active_key(tx)? else { return Ok(None) };
    let Some(lease) = schedule.leases.get(&claim.id) else { return Ok(None) };
    Ok((owner(&key)? == schedule.owner
        && lease.token == claim.token
        && lease.until > now
        && store::pending_hooks(tx, Some(claim.id))?.first().is_some_and(|head| lease.pending.same_head(head)))
    .then_some(key))
}

// This tag only travels with the in-memory attempt. No destination, body or signing key goes into KV.
fn version(event: &Delivery, site: &str) -> store::Result<[u8; 32]> {
    let fields = (site, &event.url, &event.secret, event.maker, event.missed, &event.event);
    Ok(secrets::hash(&serde_json::to_string(&fields)?))
}

enum Prepared {
    Nothing,
    HistoricalGap,
    Post(String),
}

fn prepare(tx: &Transaction, saved: &str, claim: &str, site: &str, now: Time) -> store::Result<Prepared> {
    let claim: Claim = serde_json::from_str(claim)?;
    let schedule = serde_json::from_str(saved)?;
    if current(tx, &schedule, &claim, now)?.is_none() {
        return Ok(Prepared::Nothing);
    }
    let id = claim.id;
    match store::next_for(tx, id, 0)? {
        Due::Gone | Due::Nothing { .. } => (),
        Due::Stopped { seq } => {
            store::passed_over(tx, id, seq, false)?;
        }
        Due::Reset { seq, lost } => {
            if store::passed_over(tx, id, seq, true)? && lost {
                return Ok(Prepared::HistoricalGap);
            }
        }
        Due::Send(mut event) => {
            let tag = version(&event, site)?;
            let url = std::mem::take(&mut event.url);
            let maker = event.maker;
            let post = webhook_protocol::outgoing(id, *event, site, now).ok().map(
                |post| serde_json::json!({"url": url, "maker": maker, "headers": post.headers, "body": post.body}),
            );
            return Ok(Prepared::Post(serde_json::to_string(&(tag, post))?));
        }
    }
    Ok(Prepared::Nothing)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Status(u16),
    BrokenKey,
    Timeout,
    Other,
}

#[derive(Deserialize)]
struct Outcome {
    claim: Claim,
    tag: [u8; 32],
    answer: Answer,
    received: Time,
    #[cfg(feature = "worker-checks")]
    run: Option<i64>,
}

struct Finished {
    schedule: String,
    skipped: bool,
    delivered: Option<([u8; 32], i64, Time)>,
    #[cfg(feature = "worker-checks")]
    observation: Option<([u8; 32], i64, i64, bool)>,
}

fn finish(tx: &Transaction, saved: &str, outcome: &str, site: &str, now: Time) -> store::Result<Finished> {
    let Outcome {
        claim,
        tag,
        answer,
        received,
        #[cfg(feature = "worker-checks")]
        run,
    } = serde_json::from_str(outcome)?;
    let mut schedule = serde_json::from_str(saved)?;
    let Some(key) = current(tx, &schedule, &claim, now)? else {
        return Ok(Finished {
            schedule: saved.to_owned(),
            skipped: false,
            delivered: None,
            #[cfg(feature = "worker-checks")]
            observation: None,
        });
    };
    let mut delivered = None;
    let mut skipped = false;
    #[cfg(feature = "worker-checks")]
    let mut observation = None;
    schedule.leases.remove(&claim.id);
    let id = claim.id;
    if let Due::Send(event) = store::next_for(tx, id, 0)?
        && version(&event, site)? == tag
    {
        let sent = matches!(answer, Answer::Status(200..=299));
        #[cfg(feature = "worker-checks")]
        {
            observation = run.map(|run| (incarnation(&key), run, id, sent));
        }
        if sent {
            store::record_delivery(tx, id, received, Some(event.seq))?;
            delivered = Some((incarnation(&key), id, received));
        } else {
            let reason = match answer {
                Answer::BrokenKey => "broken_key",
                Answer::Timeout => "timeout",
                Answer::Status(_) => "status",
                Answer::Other => "other",
            };
            store::webhook_retry(tx, id, event.seq, received, reason)?;
            skipped = received.0.saturating_sub(event.at.0) > KEPT && store::passed_over(tx, id, event.seq, false)?;
        }
    }
    Ok(Finished {
        schedule: serde_json::to_string(&schedule)?,
        skipped,
        delivered,
        #[cfg(feature = "worker-checks")]
        observation,
    })
}

fn failed(_: store::Error) -> JsError {
    JsError::new("Could not schedule webhooks.")
}

#[wasm_bindgen]
impl Database {
    pub fn webhook_active(&self, key: &str) -> Result<Option<bool>, JsError> {
        if self.0.kind() != Kind::Server {
            return Err(failed(store::Error::WrongSchema));
        }
        self.0.read(|tx| lifecycle::delivery_active(tx, &serde_json::from_str(key)?)).map_err(failed)
    }

    pub fn event_expiry(&self) -> Result<Option<String>, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(failed(store::Error::WrongSchema));
        }
        self.0
            .read(|tx| {
                let Some(key) = lifecycle::active_key(tx)? else { return Ok(None) };
                let at = store::event_expiry(tx)?;
                Ok(Some(serde_json::to_string(&(key, at))?))
            })
            .map_err(failed)
    }

    pub fn expire_events(&self, key: &str, now: i64) -> Result<String, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(failed(store::Error::WrongSchema));
        }
        self.0
            .write(
                |tx, out| {
                    let key = serde_json::from_str(key)?;
                    lifecycle::gate(tx, &key, false)?;
                    Ok(serde_json::to_string(&store::expire_events(tx, out, Time(now))?)?)
                },
                |_| {},
            )
            .map_err(failed)
    }

    pub fn webhook_plan(
        &self,
        saved: &str,
        now: i64,
        claim: bool,
        active: &str,
        rejected: Option<String>,
    ) -> Result<String, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(failed(store::Error::WrongSchema));
        }
        // Even a non-claiming plan must persist a future cursor reset before another append.
        self.0
            .write(
                |tx, _| {
                    let active: Vec<i64> = serde_json::from_str(active)?;
                    let rejected = rejected.as_deref().map(serde_json::from_str).transpose()?;
                    Ok(serde_json::to_string(&plan(tx, saved, Time(now), claim, &active, rejected)?)?)
                },
                |_| {},
            )
            .map_err(failed)
    }

    pub fn prepare_webhook(
        &self,
        saved: &str,
        claim: &str,
        site: &str,
        now: i64,
        lost: &Function,
    ) -> Result<Option<String>, JsError> {
        // Observe only the committed cursor change. A broken sink cannot repeat the write.
        match self.0.write(|tx, _| prepare(tx, saved, claim, site, Time(now)), |_| {}).map_err(failed)? {
            Prepared::Nothing => Ok(None),
            Prepared::HistoricalGap => {
                let _ = lost.call1(&JsValue::UNDEFINED, &JsValue::NULL);
                Ok(None)
            }
            Prepared::Post(post) => Ok(Some(post)),
        }
    }

    pub fn finish_webhook(
        &self,
        saved: &str,
        outcome: &str,
        site: &str,
        now: i64,
        counts: &Function,
        lost: &Function,
    ) -> Result<String, JsError> {
        let now = Time(now);
        let finished = self.0.write(|tx, _| finish(tx, saved, outcome, site, now), |_| {}).map_err(failed)?;
        #[cfg(feature = "worker-checks")]
        if let Some((owner, run, id, sent)) = finished.observation {
            self.note_hook(counts, owner, run, id, sent);
        }
        if finished.skipped {
            let _ = lost.call1(&JsValue::UNDEFINED, &1.into());
        }
        if let Some((owner, id, received)) = finished.delivered {
            self.arrived(counts, owner, id, received);
        }
        Ok(finished.schedule)
    }
}

impl Database {
    pub(super) fn arrived(&self, counts: &Function, owner: [u8; 32], id: i64, now: Time) {
        arrivals(counts, owner, |hooks| {
            // Recover a missed deletion without growing beyond the workspace's limit.
            if hooks.len() >= MOST as usize && !hooks.contains_key(&id) {
                let Ok(live) = self.0.read(store::webhooks) else { return };
                hooks.retain(|id, _| live.iter().any(|hook| hook.id == *id));
                if hooks.len() >= MOST as usize {
                    return;
                }
            }
            hooks.entry(id).or_insert_with(|| Minutes::new(now)).record(now);
        });
    }
}
