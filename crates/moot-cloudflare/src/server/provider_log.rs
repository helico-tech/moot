//! Server carries the run across provider I/O. Only a confirmed result under
//! the Server gate can update the one bounded aggregate. A stale continuation cannot start a run.
use std::cell::Cell;

use moot_api::ProviderCheck;
use moot_server::{
    log::{AuthFailure, Policy, event::auth},
    oidc::Why,
};

use super::*;

#[wasm_bindgen]
pub struct Snapshot {
    run: store::LogRun,
    base: Policy,
    inspect: Function,
    counts: Function,
}

#[wasm_bindgen]
impl Database {
    pub fn provider_snapshot(&self, env: &JsValue, inspect: Function, counts: Function) -> Option<Snapshot> {
        self.1.as_ref()?.provider.as_ref()?;
        let settings = crate::config(env).ok()?;
        let run = self.0.log_run(Some(deployment(env)?), Clock.now()).ok()??;
        Some(Snapshot { run, base: Policy { levels: settings.log, slow: settings.log_slow }, inspect, counts })
    }
}

#[derive(Default)]
pub(super) struct Visit {
    pub snapshot: Option<Snapshot>,
    pub returned: Cell<bool>,
    pub verified: Cell<Option<Time>>,
    pub failure: OnceCell<auth::provider_failed>,
    pub signed_in: Cell<Option<i64>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Counts {
    version: [u8; 32],
    generation: i64,
    pub provider: ProviderCheck,
    consecutive: i64,
}

impl Counts {
    pub fn read(run: &store::LogRun, read: &Function) -> Result<Self> {
        let context = run.http_context();
        let value = read.call1(&JsValue::UNDEFINED, &"provider".into()).map_err(|_| unavailable())?;
        if !value.is_undefined() {
            let saved: Self =
                serde_json::from_str(&value.as_string().ok_or_else(unavailable)?).map_err(|_| unavailable())?;
            if saved.version == context.version && saved.generation == context.generation {
                return Ok(saved);
            }
        }
        Ok(Self {
            version: context.version,
            generation: context.generation,
            provider: ProviderCheck { begun: 0, returned: 0, done: 0, failed: 0, last_done_at: None },
            consecutive: 0,
        })
    }

    pub fn failing(&self) -> bool {
        self.consecutive >= 3
    }
}

impl Visit {
    pub fn finish(&mut self, db: &Store, begun: bool, why: Option<Why>) {
        let Some(Snapshot { mut run, base, inspect, counts }) = self.snapshot.take() else { return };
        let now = Clock.now();
        if run.refresh(db, Some(run.http_context().version), now).is_err() {
            return;
        }
        let emit = |line: Option<String>| {
            if let Some(line) = line {
                let _ = inspect.call1(&JsValue::UNDEFINED, &line.into());
            }
        };
        let levels = run.effective(base, now).levels;
        if let Some(account) = self.signed_in.get() {
            emit(auth::signed_in { account, with: "provider" }.line(now, levels, None));
        }
        if let Some(why) = why.filter(|why| !matches!(why, Why::Failed | Why::Unreachable)) {
            let refusal = AuthFailure::Refused(auth::not_signed_in { with: "provider", reason: why.word() });
            emit(db.record_auth(&run, base, refusal, None, now).ok().flatten());
        }
        let failure = self.failure.take();
        if !begun && !self.returned.get() && failure.is_none() {
            return;
        }
        let failed = failure.as_ref().map(|one| one.step != "answer" && one.reason != "invalid_grant");
        if let Some(failure) = failure {
            emit(db.record_auth(&run, base, AuthFailure::Provider(failure), None, now).ok().flatten());
        }
        let Ok(mut saved) = Counts::read(&run, &counts) else { return };
        let p = &mut saved.provider;
        p.begun = p.begun.saturating_add(u64::from(begun));
        p.returned = p.returned.saturating_add(u64::from(self.returned.get()));
        let mut recovery = None;
        if let Some(streak) = failed {
            p.failed = p.failed.saturating_add(1);
            saved.consecutive = saved.consecutive.saturating_add(i64::from(streak));
        } else if let Some(at) = self.verified.get() {
            p.done = p.done.saturating_add(1);
            p.last_done_at = Some(at);
            if saved.failing() {
                recovery = Some(auth::provider_works_again { failed: saved.consecutive });
            }
            saved.consecutive = 0;
        }
        if let Ok(value) = serde_json::to_string(&saved)
            && counts.call2(&JsValue::UNDEFINED, &"provider".into(), &value.into()).is_ok()
            && let Some(recovery) = recovery
        {
            emit(recovery.line(now, levels));
        }
    }
}
