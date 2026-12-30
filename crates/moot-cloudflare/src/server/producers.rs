//! Private sinks for typed Server events. No diagnostic uses a second RPC or retries a write.
use std::cell::Cell;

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
    // Numbered calls reconcile on reply. Repair can publish several creations across awaits.
    let repair = run.filter(|_| request.is_none() && expires.is_some());
    let seen = Cell::new(Some(began));
    Rc::new(db.with_actions(repair, move |action| {
        let now = Clock.now();
        let active = seen.get().is_some_and(|last| last <= now) && expires.is_some_and(|end| now < end);
        seen.set(active.then_some(now));
        let policy = if active { effective } else { base };
        if let Some(line) = action.line(now, policy.levels, request) {
            let _ = sink.call1(&JsValue::UNDEFINED, &line.into());
        }
        seen.get()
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

    pub(super) fn signed_in(&self, account: i64, with: &'static str) {
        let Some(check) = &self.log else { return };
        let (Some(call), Some(run)) = (&check.call, &check.run) else { return };
        let now = Clock.now();
        let signed_in = moot_server::log::event::auth::signed_in { account, with };
        if let Some(line) = signed_in.line(now, run.effective(check.base, now).levels, Some(call)) {
            let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
        }
    }

    pub(super) fn refused_passkey(&self, reason: &'static str) {
        use moot_server::log::{AuthFailure, event::auth};
        let Some(check) = &self.log else { return };
        let (Some(call), Some(run)) = (&check.call, &check.run) else { return };
        let failure = AuthFailure::Refused(auth::not_signed_in { with: "passkey", reason });
        if let Ok(Some(line)) = self.db.record_auth(run, check.base, failure, Some(call), Clock.now()) {
            let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
        }
    }

    pub(super) fn wrong_key(&self, event: CredentialEvent, address: IpAddr) {
        self.credential(event);
        self.address_event(address, AddressEvent::WrongKey);
    }

    pub(super) fn address_event(&self, address: IpAddr, event: AddressEvent) {
        // Admission shares a fallback bucket if the binding supplied no usable address.
        // It is not evidence that these requests came from the same place.
        if address.is_unspecified() {
            return;
        }
        let Some(check) = self.log.as_ref().filter(|check| check.producers) else { return };
        let Some(run) = &check.run else { return };
        if let Ok(Some(line)) = self.db.record_address(run, check.base, address, event, Clock.now()) {
            let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
        }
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
    /// Called only after Workspace confirms the event and cursor transaction.
    pub fn check_lost(&self, key: &str, rows: &str, env: &JsValue, sink: Function) -> Option<bool> {
        let key = serde_json::from_str(key).ok()?;
        let rows = serde_json::from_str(rows).ok()?;
        let settings = crate::config(env).ok()?;
        let now = Clock.now();
        let run = self.0.log_run(Some(deployment(env)?), now).ok()??;
        let base = Policy { levels: settings.log, slow: settings.log_slow };
        for line in self.0.record_lost(&run, base, &key, rows, now).ok()? {
            let _ = sink.call1(&JsValue::UNDEFINED, &line.into());
        }
        Some(true)
    }

    /// A repair or a fixture approval has no HTTP request number. Use the same guarded store.
    pub fn check_actions(&self, env: &JsValue, sink: Function) -> Database {
        let Ok(settings) = crate::config(env) else { return Database(self.0.clone(), self.1.clone(), self.2.clone()) };
        let now = Clock.now();
        let base = Policy { levels: settings.log, slow: settings.log_slow };
        let run = self.0.log_run(deployment(env), now).ok().flatten();
        Database(actions(&self.0, sink, base, run.as_ref(), now, None), self.1.clone(), self.2.clone())
    }
}
