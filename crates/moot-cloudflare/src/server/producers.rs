//! Private sinks for typed Server events. No diagnostic uses a second RPC or retries a write.
use moot_api::{AskedHow, Number};
use moot_server::log::Policy;

use super::*;

fn actions(
    db: &Store,
    sink: Function,
    base: Policy,
    run: Option<&store::LogRun>,
    began: Time,
    request: Option<(Number, AskedHow)>,
) -> Rc<Store> {
    let expires = run.and_then(store::LogRun::expires);
    let effective = run.map_or(base, |run| run.effective(base, began));
    Rc::new(db.with_actions(move |action| {
        let now = Clock.now();
        let policy = if expires.is_some_and(|end| began <= now && now < end) { effective } else { base };
        if let Some(line) = action.line(now, policy.levels, request) {
            let _ = sink.call1(&JsValue::UNDEFINED, &line.into());
        }
    }))
}

impl Server {
    pub(super) fn begin_producers(&mut self, op: &'static str, bearer: bool, now: Time) {
        let Some(check) = self.log.as_mut().filter(|check| check.producers) else { return };
        let how = crate::asked_how(bearer, check.cli);
        check.call = Some(CredentialCall { op, how, number: check.number, account: None, member: None });
        self.db =
            actions(&self.db, check.inspect.clone(), check.base, check.run.as_ref(), now, Some((check.number, how)));
    }

    pub(super) fn credential(&self, event: CredentialEvent) {
        let Some(check) = &self.log else { return };
        let (Some(call), Some(run)) = (&check.call, &check.run) else { return };
        if let Ok(Some(line)) = self.db.record_credential(run, check.base, call, event, Clock.now()) {
            let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
        }
    }
}

#[wasm_bindgen]
impl Database {
    /// A repair or a fixture approval has no HTTP request number. Use the same guarded store.
    pub fn check_actions(&self, env: &JsValue, sink: Function) -> Database {
        let Ok(settings) = crate::config(env) else { return Database(self.0.clone()) };
        let now = Clock.now();
        let base = Policy { levels: settings.log, slow: settings.log_slow };
        let run = self.0.log_run(deployment(env), now).ok().flatten();
        Database(actions(&self.0, sink, base, run.as_ref(), now, None))
    }
}
