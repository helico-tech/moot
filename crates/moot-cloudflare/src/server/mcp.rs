//! Bearer-only MCP admission. Only a resolved operation can enter the ordinary dispatcher.
use super::{Command, Database, Key, Result, Server, bearer, unavailable};
use crate::mcp::{self, Reply};
use js_sys::{Function, Promise, futures::future_to_promise};
use moot_api::{ApiError, ErrorCode, Number, Scope};
use moot_server::store::AddressLimit;
use moot_server::{Clock, identity, identity::Asks, input, secrets, store, store::lifecycle};
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen::prelude::*;

/// The entry point checks Origin before reading a body, including one sent with a bearer.
#[wasm_bindgen]
pub fn mcp_origin(site: &str, origin: Option<String>, number: &str) -> std::result::Result<Option<String>, JsError> {
    let number = Number::read(number).ok_or_else(|| JsError::new("No request number"))?;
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
    Ok(refusal.as_ref().map(serde_json::to_string).transpose()?)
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
pub fn transport_unavailable(number: &str) -> std::result::Result<String, JsError> {
    refusal(number, unavailable())
}

/// Only the address from the route, method and selected HTTP headers. The body stays bytes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    workspace: Option<String>,
    address: Option<String>,
    max_upload: u64,
    method: String,
    authorization: Option<String>,
    headers: Value,
}

type WorkspaceToken = (Key, [u8; 32]);

impl Server {
    /// A bad bearer is an HTTP refusal even for discovery, malformed JSON or a wrong method.
    async fn mcp_access(&self, site: &str, head: &Head, number: Number) -> Result<Option<WorkspaceToken>> {
        let Some(token) = head.authorization.as_deref().and_then(bearer) else { return Ok(None) };
        let hash = secrets::hash(token);
        if let Some(address) = &head.workspace {
            let key =
                self.db.read(|tx| lifecycle::route(tx, &address.to_ascii_lowercase()))?.unwrap_or_else(Key::nowhere);
            if self.call::<bool>(&key, Command::McpBearer { hash, touch: false }).await? {
                return Ok(Some((key, hash)));
            }
        } else if Self::account_of_token(&self.db, site, &hash, Clock.now())?.is_some() {
            return Ok(None);
        }
        // An ended bearer may collect an answer. It is not a principal for any other call.
        if self.access.questions.waits_for(&hash, Clock.now()) {
            return Ok(None);
        }
        let route = if head.workspace.is_some() { "/{workspace}/mcp" } else { "/mcp" };
        self.transport_keys(route, moot_api::AskedHow::Mcp, Some(number));
        self.charge_address(AddressLimit::WrongToken, super::peer(head.address.as_deref()), Clock.now())?;
        Err(identity::sign_in_first())
    }

    async fn mcp_reply(
        &mut self,
        site: &str,
        head: Head,
        bytes: &[u8],
        number: Number,
        version: Option<[u8; 32]>,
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
        // server.info is the one server tool on a workspace URL. Its live token belongs
        // to Workspace: charge it there, never as an anonymous or server credential too.
        if let Some((key, hash)) = access
            && row.scope == Scope::Server
        {
            if row.id != "server.info" {
                return completed(Reply::refused(unavailable(), number));
            }
            let request = serde_json::from_value(serde_json::json!({"site": site, "op": row.id,
                "address": head.address, "max_upload": head.max_upload, "mcp_number": number}))
            .map_err(|_| JsValue::UNDEFINED)?;
            let run = self.db.log_run(version, Clock.now()).ok().flatten();
            let asks = Asks::default();
            let result = match self.call::<bool>(&key, Command::CheckScope { hash }).await {
                Ok(true) => match self.server_input(&asks, row, Ok(arguments), &request, Clock.now()) {
                    Ok(fields) => self.handle(&asks, row, fields, &request).await,
                    Err(error) => Err(error),
                },
                Ok(false) => Err(identity::sign_in_first()),
                Err(error) => Err(error),
            };
            // Only a confirmed failed write identifies a member for this warning. An
            // absent bearer or a lost handoff is not evidence that the write failed.
            if let Ok(Some(user)) = self.call::<Option<i64>>(&key, Command::McpBearer { hash, touch: true }).await
                && let Some(run) = &run
                && let Some((settings, sink)) = self.access.key_sink.get()
                && let Ok(env) = settings.call0(&JsValue::UNDEFINED)
                && let Ok(settings) = crate::config(&env)
            {
                let base = moot_server::log::Policy { levels: settings.log, slow: settings.log_slow };
                let call = super::CredentialCall {
                    op: row.id,
                    how: moot_api::AskedHow::Mcp,
                    number: Some(number),
                    account: None,
                    member: Some((key.id, user)),
                };
                super::producers::credential(&self.db, run, base, sink, &call, super::CredentialEvent::TokenNotNoted);
            }
            let mut reply = call.finish(result.map_err(way_in), number);
            // This resolved server.info never enters the ordinary dispatcher. A workspace
            // token authorizes it, but a Server operation has no Workspace caller context.
            if let Some(run) = run {
                let context = serde_json::to_string(&run.http_context()).ok();
                reply.diagnostics = serde_json::to_string(&(run.extra(&self.db, Clock.now()), context)).ok();
            }
            return completed(reply);
        }
        // Never accept raw routes, cookies, grants or approvals from the RPC envelope.
        let workspace = head.workspace.filter(|_| row.scope == Scope::Workspace);
        let request = serde_json::json!({"site": site, "workspace": workspace, "op": row.id,
            "authorization": head.authorization, "address": head.address, "max_upload": head.max_upload,
            "mcp_number": number, "content_type": "application/json", "body": arguments.to_string()});
        let pending = PendingTool { call, number };
        Ok(js_sys::Array::of2(&request.to_string().into(), &pending.into()).into())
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
    pub fn finish(self, response: &str, diagnostics: Option<String>) -> std::result::Result<JsValue, JsValue> {
        let (status, body, _, _, _, extra, context): (
            u16,
            String,
            (),
            Option<String>,
            (),
            Option<Value>,
            Option<String>,
        ) = serde_json::from_str(response).map_err(|_| JsValue::UNDEFINED)?;
        let result = if status == 200 {
            serde_json::from_str(&body).map_err(|_| unavailable())
        } else {
            Err(serde_json::from_str::<moot_api::ErrorBody>(&body).map_err(|_| JsValue::UNDEFINED)?.error)
        };
        let mut reply = self.call.finish(result, self.number);
        reply.diagnostics = diagnostics.or_else(|| serde_json::to_string(&(extra, context)).ok());
        completed(reply)
    }
}

#[wasm_bindgen]
impl Database {
    /// Refuse a foreign Origin before acquiring a body buffer or looking up a bearer.
    pub fn mcp_site(
        &self,
        address: Option<String>,
        number: &str,
        binding: Function,
    ) -> std::result::Result<Option<String>, JsError> {
        let address = super::peer(address.as_deref());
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
        env: &JsValue,
    ) -> Promise {
        let version = super::deployment(env);
        let server = Server::new(self, binding);
        let number = Number::read(number);
        let head = serde_json::from_str::<Head>(head);
        future_to_promise(async move {
            let mut server = server.ok_or(JsValue::UNDEFINED)?;
            let number = number.ok_or(JsValue::UNDEFINED)?;
            match head {
                Ok(head) if server.db.kind() == store::Kind::Server => {
                    server.mcp_reply(&site, head, &bytes, number, version).await
                }
                _ => completed(Reply::refused(unavailable(), number)),
            }
        })
    }
}
