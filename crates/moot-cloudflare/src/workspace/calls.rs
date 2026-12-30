//! One bounded, private hour of calls per workspace user. Never part of an application transaction.
use js_sys::Function;
use moot_api::{Time, Token};
use moot_server::{
    counts::Minutes,
    secrets,
    store::{self, Store, View, lifecycle::Key},
    workspace_tokens::{MOST, Target},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use wasm_bindgen::JsValue;

pub(super) struct Calls<'a> {
    pub kv: &'a Function,
    pub key: &'a Key,
}

#[derive(Serialize, Deserialize)]
struct Hour {
    owner: [u8; 32],
    tokens: BTreeMap<i64, Minutes>,
}

impl Calls<'_> {
    pub fn record(&self, db: &Store, user: i64, token: i64, now: Time) {
        self.update(user, |tokens| {
            if !tokens.contains_key(&token) && tokens.len() >= MOST as usize {
                // Expired human tokens can remain in storage. Make room only for a live one.
                let Ok(live) = db.read(|tx| store::tokens_of(tx, user, View { now, mine: None })) else { return };
                tokens.retain(|id, _| live.iter().any(|item| item.id == *id));
                if tokens.len() >= MOST as usize {
                    return;
                }
            }
            tokens.entry(token).or_insert_with(|| Minutes::new(now)).record(now);
        });
    }

    pub fn fill(&self, items: &mut [Token], now: Time) {
        let Some(first) = items.first() else { return };
        self.update(first.user_id, |tokens| {
            tokens.retain(|id, minutes| {
                let Some(item) = items.iter_mut().find(|item| item.id == *id) else { return false };
                item.last_hour = minutes.last_hour(now);
                item.last_hour != 0
            });
        });
    }

    pub fn remove(&self, target: Target) {
        self.update(target.user, |tokens| {
            tokens.remove(&target.token);
        });
    }

    fn update(&self, user: i64, work: impl FnOnce(&mut BTreeMap<i64, Minutes>)) {
        let id = JsValue::from(user.to_string());
        let Ok(value) = self.kv.call1(&JsValue::UNDEFINED, &id) else { return };
        let saved = value.as_string().unwrap_or_default();
        let key = self.key;
        let owner = secrets::hash(&format!("{}:{}:{}:{user}", key.id, key.stamp, key.generation));
        let mut hour = serde_json::from_str::<Hour>(&saved)
            .ok()
            .filter(|hour| hour.owner == owner && hour.tokens.len() <= MOST as usize)
            .unwrap_or_else(|| Hour { owner, tokens: BTreeMap::new() });
        work(&mut hour.tokens);
        let next = if hour.tokens.is_empty() {
            String::new()
        } else {
            let Ok(next) = serde_json::to_string(&hour) else { return };
            next
        };
        if next != saved {
            let _ = self.kv.call2(&JsValue::UNDEFINED, &id, &next.into());
        }
    }
}
