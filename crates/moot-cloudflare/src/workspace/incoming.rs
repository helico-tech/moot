//! Only a verified hook can reach the message writer. Do not retain the post between turns.
use js_sys::Function;
use moot_api::{ApiError, Time};
use moot_server::log::WebhookEvent;
use moot_server::store::{
    self, Hook, Out, Transaction,
    lifecycle::{self, Key},
    push_queue,
};
use moot_server::{Clock, chat, history, input, webhook_protocol};
use serde_json::Value;

use super::{Database, incarnation, json, unavailable};
use crate::delivery::{HookOutcome, report_webhook};
use crate::server::incoming::{Admission, Notification, missing};

// A stale directory entry is indistinguishable from an absent hook. A failed
// database read is not a negative lookup and must never spend address debt.
fn lookup(tx: &Transaction, key: &Key, hash: &[u8; 32]) -> store::Result<Option<Hook>> {
    if lifecycle::active_key(tx)?.as_ref() != Some(key) {
        return Ok(None);
    }
    store::webhook_behind(tx, hash)
}

fn current(tx: &Transaction, key: &Key, hash: &[u8; 32], id: i64) -> store::Result<Hook> {
    Ok(lookup(tx, key, hash)?.filter(|hook| hook.id == id).ok_or_else(missing)?)
}

/// The lookup and replay share one rollback-only transaction. Even an unexpected creation
/// cannot escape here. A genuine retry does not need either alarm, even after archival.
fn check(tx: &Transaction, key: &Key, hook: Hook, body: &str) -> store::Result<Admission> {
    let (caller, input) = webhook_protocol::incoming(key.id, hook, body.as_bytes())?;
    input::message_text(&input)?;
    let channel = store::readable(tx, &input.channel, caller.id)?;
    if let Some(nonce) = &input.nonce
        && store::message_with_nonce(tx, caller.id, nonce)?.is_some()
    {
        let send = history::send(caller.id, input, Clock.now(), |_, _| Err(store::Error::Value))?;
        let (_, created) = send(tx, &mut Out::default())?;
        if created {
            return Err(store::Error::Value);
        }
        return Ok(Admission::Received);
    }
    chat::can_write(tx, channel, caller.id)?;
    Ok(Admission::Ready(hook.id))
}

pub(super) struct Incoming<'a> {
    pub db: &'a Database,
    pub key: &'a Key,
    pub counts: &'a Function,
    pub now: Time,
    pub run: Option<i64>,
    pub number: Option<moot_api::Number>,
    pub log: &'a Function,
}

impl Incoming<'_> {
    pub async fn admit(
        &self,
        hash: [u8; 32],
        body: Result<String, ApiError>,
        turn: &super::Turn,
    ) -> Result<Value, ApiError> {
        let db = &self.db.0;
        let hook = db.read(|tx| lookup(tx, self.key, &hash))?;
        let Some(hook) = hook else { return json(Admission::Missing) };
        turn.arm().await?;
        let hook = db.read(|tx| current(tx, self.key, &hash, hook.id))?;
        // Commit independently of all input and handler errors. A rate refusal does not
        // count as a delivery failure and must not reach the statistics writer.
        if let Err(error) = db.charge_hook(self.key.id, hook.id, self.now) {
            if let store::Error::Api(error) = &error {
                self.refused(hook.id, error);
            }
            return Err(error.into());
        }
        let result = body.and_then(|body| db.read(|tx| check(tx, self.key, hook, &body)).map_err(Into::into));
        if !matches!(result, Ok(Admission::Ready(_))) {
            self.note(hook.id, result.as_ref().err());
        }
        json(result?)
    }

    pub fn post(
        &self,
        hash: [u8; 32],
        id: i64,
        body: String,
        notification: Notification,
    ) -> Result<push_queue::Notes, ApiError> {
        let db = &self.db.0;
        let result = (|| {
            db.read(|tx| current(tx, self.key, &hash, id))?;
            if matches!(notification, Notification::Failed) {
                return Err(unavailable());
            }
            let notes = db.write(
                |tx, out| {
                    let hook = current(tx, self.key, &hash, id)?;
                    let (caller, input) = webhook_protocol::incoming(self.key.id, hook, body.as_bytes())?;
                    let send = history::send(caller.id, input, Clock.now(), |_, _| Err(store::Error::Value))?;
                    let (message, created) = send(tx, out)?;
                    if created && let Notification::Armed(looking) = &notification {
                        return push_queue::enqueue(tx, self.key, message.id, looking);
                    }
                    Ok(push_queue::Notes::default())
                },
                |_| {},
            )?;
            Ok(notes)
        })();
        self.note(id, result.as_ref().err());
        result
    }

    fn refused(&self, id: i64, error: &ApiError) {
        if error.code.status() < 500
            && let Some(run) = self.run
        {
            report_webhook(self.log, self.key, run, self.number, id, vec![WebhookEvent::Refused(error.code)]);
        }
    }

    // Like native, record the result separately. A broken statistics write must never
    // turn a committed post into an invitation to send it again.
    fn note(&self, id: i64, failure: Option<&ApiError>) {
        let recovery = self.db.0.write(
            |tx, _| {
                lifecycle::gate(tx, self.key, false)?;
                match failure {
                    Some(error) => store::webhook_failed(tx, id, self.now, error.code.word()).map(|()| None),
                    None => store::delivered(tx, id, self.now, None),
                }
            },
            |_| {},
        );
        if let Some(run) = self.run {
            self.db.note_hook(self.counts, self.key, run, id, HookOutcome::Count(failure.is_none()));
        }
        if let Some(error) = failure {
            self.refused(id, error);
            return;
        }
        let busy = self.db.arrived(self.counts, incarnation(self.key), id, self.now);
        if let Some(run) = self.run {
            let mut events: Vec<_> = busy.into_iter().collect();
            if let Ok(Some((tries, waiting))) = recovery {
                events.push(WebhookEvent::WorksAgain { tries, waiting: Some(waiting) });
            }
            report_webhook(self.log, self.key, run, self.number, id, events);
        }
    }
}
