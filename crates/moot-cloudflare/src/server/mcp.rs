//! Local Worker MCP entry and Server turn. Neither the wire fixture nor a cookie supplies identity.
use super::{Command, Database, Key, Result, Server, bearer, unavailable};
use crate::mcp::{self, Reply};
use js_sys::{Function, Promise, futures::future_to_promise};
use moot_api::{ApiError, ErrorCode, Number, Scope, Who};
use moot_server::store::AddressLimit;
use moot_server::{Clock, identity, identity::Asks, input, secrets, store, store::lifecycle};
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen::prelude::*;

/// The entry point checks Origin before reading a body, including one sent with a bearer.
#[wasm_bindgen]
pub fn mcp_begin(site: &str, origin: Option<String>) -> std::result::Result<String, JsError> {
    let number = secrets::request_number().map_err(|_| JsError::new("No request number"))?;
    let refusal = origin.and_then(|origin| {
        // Fetch joins repeated fields. A later origin cannot make the first one ours.
        let same = !origin.contains(',')
            && origin
                .split_once("://")
                .zip(site.split_once("://"))
                .is_some_and(|((_, from), (_, host))| from.eq_ignore_ascii_case(host));
        (!same).then(|| {
            Reply::refused(ApiError::new(ErrorCode::Forbidden, "This request came from another site."), number)
        })
    });
    Ok(serde_json::to_string(&(number, refusal))?)
}

fn refusal(number: &str, error: ApiError) -> std::result::Result<String, JsError> {
    let number = Number::read(number).ok_or_else(|| JsError::new("No request number"))?;
    Ok(serde_json::to_string(&Reply::refused(error, number))?)
}

/// The entry reads the body after checking Origin, before looking up any bearer.
#[wasm_bindgen]
pub fn mcp_broken_body(number: &str) -> std::result::Result<String, JsError> {
    refusal(number, input::invalid("The request broke off."))
}

/// The entry still owns the request number if the Server RPC never returns a reply.
#[wasm_bindgen]
pub fn mcp_unavailable(number: &str) -> std::result::Result<String, JsError> {
    refusal(number, unavailable())
}

/// Only the address from the route, method and selected HTTP headers. The body stays bytes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    workspace: Option<String>,
    address: std::net::IpAddr,
    max_upload: u64,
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
    async fn mcp_access(&self, site: &str, head: &Head, number: Number) -> Result<Access> {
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
            access.asks.account = Self::account_of_token(&self.db, site, &hash, Clock.now())?;
            if access.asks.account.is_some() {
                return Ok(access);
            }
        }
        // An ended bearer may collect an answer. It is not a principal for any other call.
        if self.access.questions.waits_for(&hash, Clock.now()) {
            return Ok(access);
        }
        let route = if head.workspace.is_some() { "/{workspace}/mcp" } else { "/mcp" };
        self.transport_keys(route, moot_api::AskedHow::Mcp, Some(number));
        self.charge_address(AddressLimit::WrongToken, identity::address_group(head.address), Clock.now())?;
        Err(identity::sign_in_first())
    }

    async fn mcp_reply(
        &mut self,
        site: &str,
        head: Head,
        bytes: &[u8],
        number: Number,
    ) -> std::result::Result<JsValue, JsValue> {
        let way_in = |error| identity::way_in(error, Some(site.into()), head.workspace.as_deref());
        if let Err(error) = mcp::size(bytes) {
            return completed(Reply::refused(error, number));
        }
        let access = match self.mcp_access(site, &head, number).await {
            Ok(access) => access,
            Err(error) => return completed(Reply::refused(way_in(error), number)),
        };
        let scope = if head.workspace.is_some() { Scope::Workspace } else { Scope::Server };
        let mut call = match mcp::prepare(scope, &head.method, &head.headers, bytes) {
            Ok(call) => call,
            Err(reply) => return completed(reply),
        };
        let row = call.row;
        let arguments = call.arguments.take();
        let result = if row.scope == Scope::Workspace {
            if head.authorization.as_deref().and_then(bearer).is_none() {
                Err(identity::sign_in_first())
            } else {
                // The enclosing Server turn passes this directly to the ordinary dispatcher.
                // No raw route, cookie, grant or approval may come from the RPC envelope.
                let request = serde_json::json!({"site": site, "workspace": head.workspace, "op": row.id,
                    "authorization": head.authorization, "address": head.address, "max_upload": head.max_upload, "mcp_number": number, "content_type": "application/json", "body": arguments.to_string()});
                let pending = PendingTool { call, number };
                return Ok(js_sys::Array::of2(&request.to_string().into(), &pending.into()).into());
            }
        } else {
            self.transport_keys(row.id, moot_api::AskedHow::Mcp, Some(number));
            let request = serde_json::from_value(serde_json::json!({"site": site, "op": row.id,
                "authorization": head.authorization, "address": head.address, "max_upload": head.max_upload, "mcp_number": number, "content_type": "application/json"}))
            .map_err(|_| JsValue::UNDEFINED)?;
            let now = Clock.now();
            let answered = self.requester(&access.asks, &request).answered(&row, Some(&arguments));
            let charge = if let Some((key, hash)) = &access.workspace {
                // Only server.info resolves here. Its verified bearer belongs to Workspace.
                match self.call::<bool>(key, Command::CheckScope { hash: *hash }).await {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(identity::sign_in_first()),
                    Err(error) => Err(error),
                }
            } else if access.asks.account.is_some() {
                self.db.charge(&access.asks, row.limit, now).map_err(Into::into)
            } else if row.who == Who::Anyone || answered.is_some() {
                self.charge_address(AddressLimit::Anonymous, request.address(), now)
            } else if request.bearer().is_some() {
                self.charge_address(AddressLimit::WrongToken, request.address(), now)
            } else {
                Ok(())
            };
            let result = if let Err(error) = charge {
                Err(error)
            } else if let Some(answer) = answered {
                answer
            } else {
                match self.server_input(&access.asks, row, Ok(arguments), &request, now) {
                    Ok(fields) => {
                        // Server tools finish here, before the HTTP dispatcher's prearm.
                        if super::needs_access_alarm(row.id)
                            && let Err(error) = self.arm(true).await
                        {
                            return completed(Reply::refused(error, number));
                        }
                        let result = self.handle(&access.asks, row, fields, &request).await;
                        self.link_result(row.id, &result, request.address());
                        result
                    }
                    Err(error) => Err(error),
                }
            };
            // Native MCP notes a resolved server tool even on input or permission refusal. On a
            // workspace URL only server.info is in this scope and the token belongs to Workspace.
            if let Some((key, hash)) = access.workspace {
                let _ = self.call::<bool>(&key, Command::McpBearer { hash, touch: true }).await;
            } else {
                self.touch_server(&access.asks, &request).await;
            }
            result
        };
        completed(call.finish(result.map_err(way_in), number))
    }
}

fn completed(reply: Reply) -> std::result::Result<JsValue, JsValue> {
    serde_json::to_string(&reply).map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
}

/// Held in the Server isolate until the last file turn. Never serialize RPC ids through JS numbers.
#[wasm_bindgen]
pub struct PendingTool {
    call: mcp::Invocation,
    number: Number,
}

#[wasm_bindgen]
impl PendingTool {
    pub fn finish(self, response: &str) -> std::result::Result<JsValue, JsValue> {
        let (status, body, _, _, _, _, _): (u16, String, (), (), (), Option<Value>, Option<String>) =
            serde_json::from_str(response).map_err(|_| JsValue::UNDEFINED)?;
        let result = if status == 200 {
            serde_json::from_str(&body).map_err(|_| unavailable())
        } else {
            Err(serde_json::from_str::<moot_api::ErrorBody>(&body).map_err(|_| JsValue::UNDEFINED)?.error)
        };
        completed(self.call.finish(result, self.number))
    }
}

#[wasm_bindgen]
impl Database {
    /// Refuse a foreign Origin before acquiring a body buffer or looking up a bearer.
    pub fn mcp_site(
        &self,
        address: &str,
        number: &str,
        binding: Function,
    ) -> std::result::Result<Option<String>, JsError> {
        let address = identity::address_group(address.parse()?);
        let server = Server::new(self, binding).ok_or_else(|| JsError::new("No Server"))?;
        server.transport_keys("/mcp", moot_api::AskedHow::Mcp, Number::read(number));
        let result = server.charge_address(AddressLimit::WrongSite, address, Clock.now());
        result.err().map(|error| refusal(number, error)).transpose()
    }

    pub fn mcp(
        &self,
        site: String,
        head: &str,
        bytes: Vec<u8>,
        number: &str,
        binding: Function,
        arm: Function,
    ) -> Promise {
        let server = Server::new(self, binding);
        let number = Number::read(number);
        let head = serde_json::from_str::<Head>(head);
        future_to_promise(async move {
            let mut server = server.ok_or(JsValue::UNDEFINED)?;
            server.arm = Some(arm);
            let number = number.ok_or(JsValue::UNDEFINED)?;
            match head {
                Ok(head) if server.db.kind() == store::Kind::Server => {
                    server.mcp_reply(&site, head, &bytes, number).await
                }
                _ => completed(Reply::refused(unavailable(), number)),
            }
        })
    }
}
