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
    hooks: BTreeMap<i64, Progress>,
}

#[derive(Serialize, Deserialize)]
struct Progress {
    pending: PendingHook,
    // SQL tries counts the whole run of failures, even across a skipped event.
    stage: usize,
    lease: Option<Lease>,
}

#[derive(Serialize, Deserialize)]
struct Lease {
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
    wake: Option<Time>,
}

fn owner(key: &lifecycle::Key) -> store::Result<[u8; 32]> {
    Ok(secrets::hash(&serde_json::to_string(key)?))
}

impl Progress {
    fn resume(pending: PendingHook, old: Option<Self>) -> Self {
        if let Some(p) = old {
            if p.pending == pending {
                return p;
            }
            // Cleanup or pass-over changed the head without ending the failure run.
            if p.pending.tries == pending.tries && p.pending.failed_at == pending.failed_at {
                return Self { pending, stage: 0, lease: None };
            }
        }
        // Missing hints, or a failure committed before we saved them. Respect the SQL backoff.
        let stage = pending.tries.clamp(0, RETRY_SECONDS.len() as i64) as usize;
        Self { pending, stage, lease: None }
    }

    fn ready_at(&self, now: Time) -> Time {
        let mut due = now;
        if !self.pending.reset
            && let Some(at) = self.pending.failed_at
            && self.stage > 0
        {
            let delay = RETRY_SECONDS[(self.stage - 1).min(RETRY_SECONDS.len() - 1)] as i64 * 1000;
            due = Time(at.0.saturating_add(delay));
        }
        if let Some(lease) = &self.lease
            && lease.until.0 <= now.0 + LEASE_MS
        {
            due = due.max(lease.until);
        }
        due
    }
}

fn plan(tx: &Transaction, saved: &str, now: Time, claim: bool) -> store::Result<Plan> {
    let Some(key) = lifecycle::active_key(tx)? else { return Ok(Plan::default()) };
    let owner = owner(&key)?;
    let mut previous = serde_json::from_str::<Schedule>(saved).unwrap_or_default();
    if previous.owner != owner {
        previous = Schedule::default();
    }
    let schedule = Schedule { owner, after: previous.after, hooks: BTreeMap::new() };
    let mut plan = Plan { workspace: Some(key.id), schedule, ..Plan::default() };
    let mut hooks = store::pending_hooks(tx, None)?;
    hooks.sort_by_key(|h| (h.id <= previous.after, h.id));
    for pending in hooks {
        let id = pending.id;
        let mut progress = Progress::resume(pending, previous.hooks.remove(&id));
        if progress.pending.seq.is_some() || progress.pending.reset {
            let mut due = progress.ready_at(now);
            if due <= now {
                if claim && plan.claims.len() < BATCH {
                    let token = secrets::uid()?;
                    due = Time(now.0 + LEASE_MS);
                    progress.lease = Some(Lease { token, until: due });
                    plan.claims.push(Claim { id, token });
                    plan.schedule.after = id;
                } else {
                    due = now;
                }
            }
            plan.wake = Some(plan.wake.map_or(due, |at| at.min(due)));
        }
        plan.schedule.hooks.insert(id, progress);
    }
    Ok(plan)
}

// A lease never grants authority. Recheck the object and SQL head before posting and again on return.
fn current<'a>(
    tx: &Transaction,
    schedule: &'a mut Schedule,
    claim: &Claim,
    now: Time,
) -> store::Result<Option<&'a mut Progress>> {
    let Some(key) = lifecycle::active_key(tx)? else { return Ok(None) };
    let Some(p) = schedule.hooks.get_mut(&claim.id) else { return Ok(None) };
    if owner(&key)? != schedule.owner
        || !p.lease.as_ref().is_some_and(|l| l.token == claim.token && l.until > now)
        || store::pending_hooks(tx, Some(claim.id))?.first() != Some(&p.pending)
    {
        return Ok(None);
    }
    Ok(Some(p))
}

// This tag only travels with the in-memory attempt. No destination, body or signing key goes into KV.
fn version(event: &Delivery, site: &str) -> store::Result<[u8; 32]> {
    let fields = (site, &event.url, &event.secret, event.maker, event.missed, &event.event);
    Ok(secrets::hash(&serde_json::to_string(&fields)?))
}

fn prepare(tx: &Transaction, saved: &str, claim: &str, site: &str, now: Time) -> store::Result<Option<String>> {
    let claim: Claim = serde_json::from_str(claim)?;
    let mut schedule = serde_json::from_str(saved)?;
    if current(tx, &mut schedule, &claim, now)?.is_none() {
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
    let Some(p) = current(tx, &mut schedule, &claim, now)? else { return Ok(saved.to_owned()) };
    p.lease = None;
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
            store::webhook_failed(tx, id, now, reason)?;
            p.pending.failed_at = Some(now);
            p.pending.tries += 1;
            p.stage = p.stage.saturating_add(1).min(RETRY_SECONDS.len());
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
    pub fn webhook_plan(&self, saved: &str, now: i64, claim: bool) -> Result<String, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(failed(store::Error::WrongSchema));
        }
        self.0.read(|tx| Ok(serde_json::to_string(&plan(tx, saved, Time(now), claim)?)?)).map_err(failed)
    }

    pub fn prepare_webhook(&self, saved: &str, claim: &str, site: &str, now: i64) -> Result<Option<String>, JsError> {
        self.0.write(|tx, _| prepare(tx, saved, claim, site, Time(now)), |_| {}).map_err(failed)
    }

    pub fn finish_webhook(&self, saved: &str, outcome: &str, site: &str, now: i64) -> Result<String, JsError> {
        self.0.write(|tx, _| finish(tx, saved, outcome, site, Time(now)), |_| {}).map_err(failed)
    }
}
