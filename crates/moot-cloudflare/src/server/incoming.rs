//! The entry hashes the token; the Server never sees the URL.

use super::{Command, Database, Key, Result, Server, response, unavailable};
use js_sys::{Function, Promise, futures::future_to_promise};
use moot_api::{ApiError, ErrorCode, Time};
use moot_server::{
    input, secrets,
    store::{self, AddressLimit, lifecycle},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn incoming_hash(token: &str) -> Vec<u8> {
    secrets::hash(token).to_vec()
}

/// Even with no sender, Workspace must arm event recovery before a new message.
#[derive(Serialize, Deserialize)]
pub enum Notification {
    Disabled,
    Armed(Vec<i64>),
    Failed,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    workspace: String,
    hash: Option<[u8; 32]>,
    address: Option<String>,
    now: Time,
    run: Option<i64>,
    number: moot_api::Number,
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

impl Server {
    async fn incoming(&self, head: Head, bytes: Option<Vec<u8>>, before: Option<Function>) -> Result<Value> {
        // A path that could not be decoded is not a credential lookup.
        let hash = head.hash.ok_or_else(missing)?;
        self.transport_keys("/{workspace}/hooks/{token}", moot_api::AskedHow::Http, Some(head.number));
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
        match self
            .call(&key, Command::Incoming { hash, body: body.clone(), run: head.run, number: Some(head.number) })
            .await?
        {
            Admission::Missing => {
                self.charge_address(AddressLimit::WrongWebhook, super::peer(head.address.as_deref()), head.now)?;
                Err(missing())
            }
            Admission::Received => Ok(Value::Null),
            Admission::Ready(id) => {
                // The Server turn spans both calls. Report a failed prearm to the Workspace
                // too, so it can note the refusal without ever committing a message.
                let notification = match before {
                    None => Notification::Disabled,
                    Some(before) => {
                        self.prepare_push(&before, &key).await.map_or(Notification::Failed, Notification::Armed)
                    }
                };
                self.call(
                    &key,
                    Command::Post { hash, id, body: body?, notification, run: head.run, number: Some(head.number) },
                )
                .await
            }
        }
    }
}

#[wasm_bindgen]
impl Database {
    pub fn incoming(&self, head: &str, bytes: Option<Vec<u8>>, binding: Function, before: Option<Function>) -> Promise {
        let server = Server::new(self, binding);
        let head = serde_json::from_str(head);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            response(match head {
                Ok(head) if server.db.kind() == store::Kind::Server => server.incoming(head, bytes, before).await,
                _ => Err(unavailable()),
            })
        })
    }
}
