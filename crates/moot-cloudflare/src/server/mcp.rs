//! Local Worker MCP entry and Server turn. Neither the wire fixture nor a cookie supplies identity.
use super::{Command, Database, Key, Principal, Result, Server, bearer, unavailable};
use crate::mcp::{self, Reply};
use js_sys::{Function, Promise, futures::future_to_promise};
use moot_api::{ApiError, ErrorCode, Number, Scope};
use moot_server::{Clock, identity, identity::Asks, row::Row, secrets, store, store::lifecycle};
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen::prelude::*;

/// The entry point checks Origin before reading a body, including one sent with a bearer.
#[wasm_bindgen]
pub fn mcp_begin(site: &str, origin: Option<String>) -> std::result::Result<String, JsError> {
    let number = secrets::request_number().map_err(|_| JsError::new("No request number"))?;
    let refusal = origin.and_then(|origin| {
        let same = origin
            .split_once("://")
            .zip(site.split_once("://"))
            .is_some_and(|((_, from), (_, host))| from.eq_ignore_ascii_case(host));
        (!same).then(|| {
            Reply::refused(ApiError::new(ErrorCode::Forbidden, "This request came from another site."), number)
        })
    });
    Ok(serde_json::to_string(&(number, refusal))?)
}

/// Only the address from the route, method and selected HTTP headers. The body stays bytes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    workspace: Option<String>,
    method: String,
    authorization: Option<String>,
    headers: Value,
}

struct Access {
    asks: Asks,
    workspace: Option<(Key, [u8; 32])>,
}

impl Server {
    /// A bad bearer is an HTTP refusal even for discovery, malformed JSON or a wrong method.
    async fn mcp_access(&self, site: &str, head: &Head) -> Result<Access> {
        let mut access = Access { asks: Asks::default(), workspace: None };
        let Some(token) = head.authorization.as_deref().and_then(bearer) else { return Ok(access) };
        let hash = secrets::hash(token);
        if let Some(address) = &head.workspace {
            let key =
                self.db.read(|tx| lifecycle::route(tx, &address.to_ascii_lowercase()))?.unwrap_or_else(Key::nowhere);
            if self.call::<bool>(&key, Command::McpBearer { hash, touch: false }).await? {
                access.workspace = Some((key, hash));
                return Ok(access);
            }
        } else {
            access.asks.account = self.account_of_token(site, &hash, Clock.now())?;
            if access.asks.account.is_some() {
                return Ok(access);
            }
        }
        Err(identity::sign_in_first())
    }

    async fn mcp_call(&self, site: &str, access: Access, row: Row, arguments: Value) -> Result<Value> {
        if row.scope == Scope::Workspace {
            let (key, hash) = access.workspace.ok_or_else(identity::sign_in_first)?;
            // Recheck the generation and the live token at the ordinary Workspace dispatch boundary.
            let command = Command::Call {
                principal: Principal::Bearer(hash),
                site: site.into(),
                op: row.id.into(),
                content_type: Some("application/json".into()),
                body: arguments.to_string(),
            };
            return self.call::<Result<Value>>(&key, command).await?;
        }
        let result = match Self::server_input(&access.asks, row, Ok(arguments), site) {
            Ok(fields) => self.handle(&access.asks, row, fields, site, false).await,
            Err(error) => Err(error),
        };
        // Native MCP notes a resolved server tool even on input or permission refusal. On a
        // workspace URL only server.info is in this scope and the token belongs to Workspace.
        if let Some((key, hash)) = access.workspace {
            let _ = self.call::<bool>(&key, Command::McpBearer { hash, touch: true }).await;
        } else {
            self.touch(&access.asks);
        }
        result
    }

    async fn mcp_reply(&self, site: &str, head: Head, bytes: &[u8], number: Number) -> Reply {
        let way_in = |error| identity::way_in(error, Some(site.into()), head.workspace.as_deref());
        if let Err(error) = mcp::size(bytes) {
            return Reply::refused(error, number);
        }
        let access = match self.mcp_access(site, &head).await {
            Ok(access) => access,
            Err(error) => return Reply::refused(way_in(error), number),
        };
        let scope = if head.workspace.is_some() { Scope::Workspace } else { Scope::Server };
        let mut call = match mcp::prepare(scope, &head.method, &head.headers, bytes) {
            Ok(call) => call,
            Err(reply) => return reply,
        };
        let result = self.mcp_call(site, access, call.row, call.arguments.take()).await;
        call.finish(result.map_err(way_in), number)
    }
}

#[wasm_bindgen]
impl Database {
    pub fn mcp(&self, site: String, head: &str, bytes: Vec<u8>, number: &str, binding: Function) -> Promise {
        let server = Server { db: self.0.clone(), binding };
        let number = Number::read(number);
        let head = serde_json::from_str::<Head>(head);
        future_to_promise(async move {
            let number = number.ok_or(JsValue::UNDEFINED)?;
            let reply = match head {
                Ok(head) if server.db.kind() == store::Kind::Server => {
                    server.mcp_reply(&site, head, &bytes, number).await
                }
                _ => Reply::refused(unavailable(), number),
            };
            serde_json::to_string(&reply).map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
        })
    }
}
