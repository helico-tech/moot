//! Local checks only. The entry hashes the token; the Server never sees the URL.
use std::net::IpAddr;

use super::{Command, Database, Key, Result, Server, response, unavailable};
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{ApiError, ErrorCode, Time};
use moot_server::{
    identity, input, secrets,
    store::{self, AddressLimit, lifecycle},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn incoming_begin(token: Option<String>) -> std::result::Result<String, JsError> {
    let number = secrets::request_number().map_err(|_| JsError::new("No request number"))?;
    Ok(serde_json::to_string(&(number, token.as_deref().map(secrets::hash)))?)
}

/// The entry adds its trusted request number to this same error envelope on every refusal.
#[wasm_bindgen]
pub fn incoming_unavailable() -> std::result::Result<JsValue, JsValue> {
    response(Err(unavailable()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    workspace: String,
    hash: Option<[u8; 32]>,
    address: IpAddr,
    now: Time,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Admission {
    Missing,
    Received,
    Ready(i64),
}

pub(crate) fn missing() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "There is nothing here.")
}

async fn prepare(before: Function, key: &Key) -> Option<Vec<i64>> {
    let promise = before.call1(&JsValue::UNDEFINED, &key.address.as_str().into()).ok()?.dyn_into::<Promise>().ok()?;
    let reply = JsFuture::from(promise).await.ok()?.as_string()?;
    let (marked, looking): (Key, Vec<i64>) = serde_json::from_str(&reply).ok()?;
    (&marked == key).then_some(looking)
}

impl Server {
    async fn incoming(&self, head: Head, bytes: Option<Vec<u8>>, before: Function) -> Result<Value> {
        // A path that could not be decoded is not a credential lookup.
        let hash = head.hash.ok_or_else(missing)?;
        let key =
            self.db.read(|tx| lifecycle::route(tx, &head.workspace.to_ascii_lowercase()))?.unwrap_or_else(Key::nowhere);
        // Defer all body errors until after authentication and the correct charge. Invalid
        // UTF-8 is malformed JSON, never a successful post with replacement characters.
        let body = match bytes {
            None => Err(input::invalid("The request broke off.")),
            Some(bytes) if bytes.len() > 256 * 1024 => {
                Err(ApiError::new(ErrorCode::TooLarge, "That is too much for one request."))
            }
            Some(bytes) => Ok(String::from_utf8(bytes).unwrap_or_default()),
        };
        match self.call(&key, Command::Incoming { hash, body: body.clone() }).await? {
            Admission::Missing => {
                self.db.charge_address(AddressLimit::WrongWebhook, identity::address_group(head.address), head.now)?;
                Err(missing())
            }
            Admission::Received => Ok(Value::Null),
            Admission::Ready(id) => {
                // The Server turn spans both calls. Report a failed prearm to the Workspace
                // too, so it can note the refusal without ever committing a message.
                let looking = prepare(before, &key).await;
                self.call(&key, Command::Post { hash, id, body: body?, looking }).await
            }
        }
    }
}

#[wasm_bindgen]
impl Database {
    pub fn incoming(&self, head: &str, bytes: Option<Vec<u8>>, binding: Function, before: Function) -> Promise {
        let server = Server { db: self.0.clone(), binding };
        let head = serde_json::from_str(head);
        future_to_promise(async move {
            response(match head {
                Ok(head) if server.db.kind() == store::Kind::Server => server.incoming(head, bytes, before).await,
                _ => Err(unavailable()),
            })
        })
    }
}
