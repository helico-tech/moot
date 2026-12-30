//! Server schedules offers; only Workspace can consume one and prepare a signed post.
use std::time::Duration;

use moot_api::{ApiError, Time};
use moot_server::store::{
    self, Store,
    lifecycle::Key,
    push_expiry,
    push_queue::{self, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::{
    Database,
    server::{json, unavailable},
};

#[derive(Serialize, Deserialize)]
pub enum Push {
    Expire(push_expiry::Check),
    Page(i64),
    Browsers(push_queue::Needed),
    Take {
        target: Target,
        workspaces: Option<u32>,
        looking: bool,
        site: String,
    },
    Gone(i64),
    #[cfg(feature = "worker-checks")]
    Message {
        nonce: String,
        looking: Vec<i64>,
    },
}

#[derive(Serialize, Deserialize)]
pub struct Refresh {
    pub user: i64,
    pub expires: Time,
    pub ended: Option<push_expiry::Off>,
    pub approval: Option<(crate::workspace::Authority, Time)>,
}

/// Commit a checked browser for the session that is keeping it. Approval, if
/// required, belongs to Server and may only be completed after this returns.
pub fn keep(
    db: &Store,
    key: &Key,
    uid: &store::Uid,
    new: &store::Subscription,
    refresh: Refresh,
) -> store::Result<usize> {
    use moot_server::{Clock, identity, push_protocol};
    let browser = push_protocol::check(new)?;
    db.write(
        |tx, _| {
            store::lifecycle::gate(tx, key, false)?;
            if refresh.user != new.user_id || store::user_of_account(tx, uid)?.map(|(id, _)| id) != Some(refresh.user) {
                return Err(identity::no_workspace().into());
            }
            let now = Clock.now();
            if now.0 >= refresh.expires.0 {
                return Err(identity::sign_in_first().into());
            }
            if let Some((requester, until)) = refresh.approval
                && (now.0 >= until.0 || requester.uid != *uid || requester.check(tx, key, now)?.id != new.user_id)
            {
                return Err(moot_server::questions::page_over().into());
            }
            if let Some(off) = refresh.ended {
                off.remove(tx, new)?;
            }
            browser.keep(tx, now)
        },
        |_| {},
    )
}

pub fn workspace(db: &Store, key: &Key, command: Push) -> Result<Value, ApiError> {
    match command {
        Push::Expire(check) => json(db.write(|tx, _| push_expiry::check(tx, key, check), |_| {})?),
        Push::Browsers(needed) => json(db.read(|tx| push_queue::browsers(tx, key, needed))?),
        Push::Page(after) => json(db.read(|tx| push_queue::page(tx, key, after))?),
        Push::Gone(browser) => json(db.write(|tx, _| push_queue::gone(tx, key, browser), |_| {})?),
        Push::Take { target, workspaces, looking, site } => {
            let taken = db.write(|tx, _| push_queue::take(tx, key, &target, workspaces.is_some(), looking), |_| {})?;
            let (news, digest) = match taken {
                Some(push_queue::Taken::Post(news, digest)) => (news, digest),
                Some(push_queue::Taken::Skipped(reason)) => return Ok(serde_json::json!({"skipped": reason})),
                None => return Ok(Value::Null),
            };
            let count = workspaces.ok_or_else(unavailable)?;
            let post = news.encrypt(count, Some(&site)).map_err(|_| unavailable())?;
            let headers = post
                .headers()
                .iter()
                .map(|(name, value)| Ok((name.as_str(), value.to_str().map_err(|_| unavailable())?)))
                .collect::<Result<Vec<_>, ApiError>>()?;
            Ok(
                serde_json::json!({"url": post.uri().to_string(), "headers": headers, "body": post.body(), "digest": digest}),
            )
        }
        #[cfg(feature = "worker-checks")]
        Push::Message { nonce, looking } => {
            use moot_api::{ChannelRef, SendMessage};
            let input = SendMessage {
                channel: ChannelRef::Id(1),
                text: "@channel synthetic message".into(),
                nonce: Some(nonce),
                thread_id: None,
                file_ids: vec![],
            };
            let send = moot_server::history::send(1, input, moot_server::Clock.now(), |_, _| Err(store::Error::Value))?;
            json(db.write(
                |tx, out| {
                    store::lifecycle::gate(tx, key, false)?;
                    let (message, created) = send(tx, out)?;
                    if !created {
                        return Ok(None);
                    }
                    let id = message.id;
                    Ok(Some(push_queue::enqueue(tx, key, id, &looking)?.dropped))
                },
                |_| {},
            )?)
        }
    }
}

fn failed(_: store::Error) -> JsError {
    JsError::new("Could not schedule notifications.")
}

#[wasm_bindgen]
impl Database {
    pub fn push_expiry(&self) -> Result<Option<i64>, JsError> {
        self.0.read(push_expiry::wake).map_err(failed)
    }

    pub fn push_mark(&self, address: &str, now: i64) -> Result<String, JsError> {
        self.0
            .write(|tx, _| Ok(serde_json::to_string(&push_queue::mark(tx, address, Time(now))?)?), |_| {})
            .map_err(failed)
    }

    pub fn push_visit(&self, now: i64) -> Result<String, JsError> {
        self.0.write(|tx, _| Ok(serde_json::to_string(&push_queue::visit(tx, Time(now))?)?), |_| {}).map_err(failed)
    }

    pub fn push_wake(&self) -> Result<Option<i64>, JsError> {
        self.0.read(push_queue::wake).map_err(failed)
    }

    pub fn push_select(&self, visit: &str, page: &str, running: &str, now: i64) -> Result<String, JsError> {
        self.0
            .write(
                |tx, _| {
                    let (key, after) = serde_json::from_str(visit)?;
                    let running: Vec<_> = serde_json::from_str(running)?;
                    let selection =
                        push_queue::select(tx, &key, after, serde_json::from_str(page)?, &running, Time(now))?;
                    Ok(serde_json::to_string(&selection)?)
                },
                |_| {},
            )
            .map_err(failed)
    }

    pub fn push_session(&self, attempt: &str, now: i64) -> Result<Option<u32>, JsError> {
        self.0.read(|tx| push_queue::session(tx, &serde_json::from_str(attempt)?, Time(now))).map_err(failed)
    }

    pub fn push_recover(&self, key: &str, now: i64) -> Result<(), JsError> {
        self.0.write(|tx, _| push_queue::recover(tx, &serde_json::from_str(key)?, Time(now)), |_| {}).map_err(failed)
    }

    pub fn push_released(&self, now: i64, resume: Option<String>) -> Result<(), JsError> {
        self.0
            .write(
                |tx, _| {
                    let resume = resume.as_deref().map(serde_json::from_str).transpose()?;
                    push_queue::released(tx, resume, Time(now))
                },
                |_| {},
            )
            .map_err(failed)
    }
}

#[wasm_bindgen]
pub fn push_destination(url: &str) -> bool {
    moot_server::push_protocol::service_of(url).is_some()
}

#[wasm_bindgen]
#[derive(Default)]
pub struct QuietAddresses(moot_server::push_turns::Silence<Duration>);

#[wasm_bindgen]
impl QuietAddresses {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rests(&self, address: &str, now: u64) -> bool {
        self.0.rests(address, Duration::from_millis(now))
    }

    pub fn note(&mut self, address: &str, answered: bool, now: u64) -> bool {
        self.0.note(address, answered, Duration::from_millis(now))
    }
}
