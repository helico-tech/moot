//! One Workspace alarm. SQLite owns delivery and failures; the small scheduling hints can be lost.
use std::collections::BTreeMap;

use moot_api::Time;
use moot_server::secrets;
use moot_server::store::{self, Delivery, Due, Kind, PendingHook, Transaction, Uid, lifecycle};
use moot_server::webhook_protocol::{self, KEPT, RETRY_SECONDS};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::Database;

const BATCH: usize = 4;
const LEASE_MS: i64 = 30_000;

#[derive(Serialize, Deserialize, Default)]
struct Schedule {
    owner: [u8; 32],
    after: i64,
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
    id: i64,
    token: Uid,
}

#[derive(Serialize, Default)]
struct Plan {
    workspace: Option<i64>,
    schedule: Schedule,
    claims: Vec<Claim>,
    cancel: Vec<i64>,
    wake: Option<Time>,
}

fn owner(key: &lifecycle::Key) -> store::Result<[u8; 32]> {
    Ok(secrets::hash(&serde_json::to_string(key)?))
}

fn ready_at(pending: &PendingHook, now: Time) -> Time {
    if !pending.reset
        && pending.seq == pending.retry_seq
        && let Some(at) = pending.failed_at
        && pending.retry_stage > 0
    {
        let delay = RETRY_SECONDS[(pending.retry_stage as usize - 1).min(RETRY_SECONDS.len() - 1)] as i64 * 1000;
        return Time(at.0.saturating_add(delay));
    }
    now
}

fn plan(tx: &Transaction, saved: &str, now: Time, claim: bool, active: &[i64]) -> store::Result<Plan> {
    let Some(key) = lifecycle::active_key(tx)? else { return Ok(Plan::default()) };
    let owner = owner(&key)?;
    let mut previous = serde_json::from_str::<Schedule>(saved).unwrap_or_default();
    if previous.owner != owner {
        previous = Schedule::default();
    }
    let schedule = Schedule { owner, after: previous.after, leases: BTreeMap::new() };
    let mut plan = Plan { workspace: Some(key.id), schedule, ..Plan::default() };
    let mut hooks = store::pending_hooks(tx, None)?;
    // Only committed state can cancel a delivery, never the id in a request or a missing lease.
    plan.cancel.extend(active.iter().filter(|&&id| !hooks.iter().any(|hook| hook.id == id)));
    hooks.sort_by_key(|h| (h.id <= previous.after, h.id));
    let recovery = Time(now.0 + LEASE_MS);
    for pending in hooks {
        if pending.seq.is_none() && !pending.reset {
            continue;
        }
        let id = pending.id;
        let mut due = ready_at(&pending, now);
        if let Some(lease) = previous.leases.remove(&id)
            && lease.pending == pending
            && lease.until > now
            && lease.until <= recovery
        {
            due = due.max(lease.until);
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
                plan.claims.push(Claim { id, token });
                plan.schedule.after = id;
            }
        }
        plan.wake = Some(plan.wake.map_or(due, |at| at.min(due)));
    }
    Ok(plan)
}

// A lease never grants authority. Recheck the object and SQL head before posting and again on return.
fn current(tx: &Transaction, schedule: &Schedule, claim: &Claim, now: Time) -> store::Result<bool> {
    let Some(key) = lifecycle::active_key(tx)? else { return Ok(false) };
    let Some(lease) = schedule.leases.get(&claim.id) else { return Ok(false) };
    Ok(owner(&key)? == schedule.owner
        && lease.token == claim.token
        && lease.until > now
        && store::pending_hooks(tx, Some(claim.id))?.first() == Some(&lease.pending))
}

// This tag only travels with the in-memory attempt. No destination, body or signing key goes into KV.
fn version(event: &Delivery, site: &str) -> store::Result<[u8; 32]> {
    let fields = (site, &event.url, &event.secret, event.maker, event.missed, &event.event);
    Ok(secrets::hash(&serde_json::to_string(&fields)?))
}

fn prepare(tx: &Transaction, saved: &str, claim: &str, site: &str, now: Time) -> store::Result<Option<String>> {
    let claim: Claim = serde_json::from_str(claim)?;
    let schedule = serde_json::from_str(saved)?;
    if !current(tx, &schedule, &claim, now)? {
        return Ok(None);
    }
    let id = claim.id;
    match store::next_for(tx, id, 0)? {
        Due::Gone | Due::Nothing { .. } => (),
        Due::Stopped { seq } => {
            store::passed_over(tx, id, seq, false)?;
        }
        Due::Reset { seq, .. } => {
            store::passed_over(tx, id, seq, true)?;
        }
        Due::Send(mut event) => {
            let tag = version(&event, site)?;
            let url = std::mem::take(&mut event.url);
            let maker = event.maker;
            let post = webhook_protocol::outgoing(id, *event, site, now).ok().map(
                |post| serde_json::json!({"url": url, "maker": maker, "headers": post.headers, "body": post.body}),
            );
            return Ok(Some(serde_json::to_string(&(tag, post))?));
        }
    }
    Ok(None)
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
}

fn finish(tx: &Transaction, saved: &str, outcome: &str, site: &str, now: Time) -> store::Result<String> {
    let Outcome { claim, tag, answer } = serde_json::from_str(outcome)?;
    let mut schedule = serde_json::from_str(saved)?;
    if !current(tx, &schedule, &claim, now)? {
        return Ok(saved.to_owned());
    }
    schedule.leases.remove(&claim.id);
    let id = claim.id;
    if let Due::Send(event) = store::next_for(tx, id, 0)?
        && version(&event, site)? == tag
    {
        if matches!(answer, Answer::Status(200..=299)) {
            store::delivered(tx, id, now, Some(event.seq))?;
        } else {
            let reason = match answer {
                Answer::BrokenKey => "broken_key",
                Answer::Timeout => "timeout",
                Answer::Status(_) => "status",
                Answer::Other => "other",
            };
            store::webhook_retry(tx, id, event.seq, now, reason)?;
            if now.0.saturating_sub(event.at.0) > KEPT {
                store::passed_over(tx, id, event.seq, false)?;
            }
        }
    }
    Ok(serde_json::to_string(&schedule)?)
}

fn failed(_: store::Error) -> JsError {
    JsError::new("Could not schedule webhooks.")
}

#[wasm_bindgen]
impl Database {
    pub fn webhook_plan(&self, saved: &str, now: i64, claim: bool, active: &str) -> Result<String, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(failed(store::Error::WrongSchema));
        }
        self.0
            .read(|tx| {
                let active: Vec<i64> = serde_json::from_str(active)?;
                Ok(serde_json::to_string(&plan(tx, saved, Time(now), claim, &active)?)?)
            })
            .map_err(failed)
    }

    pub fn prepare_webhook(&self, saved: &str, claim: &str, site: &str, now: i64) -> Result<Option<String>, JsError> {
        self.0.write(|tx, _| prepare(tx, saved, claim, site, Time(now)), |_| {}).map_err(failed)
    }

    pub fn finish_webhook(&self, saved: &str, outcome: &str, site: &str, now: i64) -> Result<String, JsError> {
        self.0.write(|tx, _| finish(tx, saved, outcome, site, Time(now)), |_| {}).map_err(failed)
    }
}
