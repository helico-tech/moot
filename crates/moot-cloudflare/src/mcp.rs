//! Local stateless MCP transport. No credentials, storage or public entry point.
mod negotiate;

use moot_api::{ApiError, ErrorBody, ErrorCode, Number, Scope, ServerInfo};
use moot_server::{VERSION, identity, input, mcp_tools, row::Row};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use wasm_bindgen::prelude::*;

const JSON: &str = "application/json";
const LIMIT: usize = 256 * 1024;

#[derive(Serialize)]
pub(crate) struct Reply {
    status: u16,
    kind: Option<&'static str>,
    body: String,
}

impl Reply {
    pub(crate) fn refused(error: ApiError, number: Number) -> Self {
        let error = ApiError { request: Some(number), ..error };
        Self::json(error.code.status(), json!(ErrorBody { error }))
    }

    fn result(id: &Value, modern: bool, mut result: Value) -> Self {
        if !modern && let Some(map) = result.as_object_mut() {
            for key in ["resultType", "ttlMs", "cacheScope"] {
                map.remove(key);
            }
        }
        Self::rpc(200, Some(id), "result", result)
    }

    fn plain(status: u16, text: impl Into<String>) -> Self {
        Self { status, kind: None, body: text.into() }
    }

    fn json(status: u16, body: Value) -> Self {
        Self { status, kind: Some(JSON), body: body.to_string() }
    }

    fn rpc(status: u16, id: Option<&Value>, key: &str, value: Value) -> Self {
        let mut body = json!({"jsonrpc":"2.0"});
        if let Some(id) = id {
            body["id"] = id.clone();
        }
        body[key] = value;
        Self::json(status, body)
    }

    fn error(id: Option<&Value>, code: i32, message: impl Into<String>) -> Self {
        Self::rpc(400, id, "error", json!({"code":code,"message":message.into()}))
    }
}

// Neither commas nor semicolons in quoted Accept parameters separate media types or weights.
fn parts(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let (mut quoted, mut escaped) = (false, false);
    text.split(move |c| {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        }
        !quoted && c == separator
    })
    .map(str::trim)
}

fn accepts(header: &str, kind: &str) -> bool {
    parts(header, ',').any(|item| {
        let mut fields = parts(item, ';');
        fields.next().is_some_and(|s| s.eq_ignore_ascii_case(kind))
            && !fields.any(|field| {
                field.split_once('=').is_some_and(|(key, value)| {
                    key.trim().eq_ignore_ascii_case("q")
                        && matches!(value.trim(), "0" | "0." | "0.0" | "0.00" | "0.000")
                })
            })
    })
}

// Deserialize named envelope fields directly: a JSON map alone would silently accept two ids or methods.
#[derive(Deserialize)]
struct Message {
    jsonrpc: String,
    #[serde(default, deserialize_with = "present")]
    id: Option<Value>,
    method: String,
    #[serde(default, deserialize_with = "parameters")]
    params: Value,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// Keep integer tokens exact. For decimal or exponent notation, only accept unambiguous whole numbers.
fn rpc_id(value: Value) -> Option<Value> {
    if value.is_string() || value.is_i64() {
        return Some(value);
    }
    if !value.is_f64() {
        return None;
    }
    let number = value.as_f64()?;
    if number.abs() >= (1_u64 << 53) as f64 || number.trunc() != number {
        return None;
    }
    Some((number as i64).into())
}

// Only a well-formed response gets the stateless refusal. Read the original bytes so duplicate
// fields cannot disguise an invalid envelope. Errors may omit the id; results cannot.
fn response(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Failure {
        #[serde(rename = "code")]
        _code: i32,
        #[serde(rename = "message")]
        _message: String,
        #[serde(rename = "data")]
        _data: Option<serde::de::IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct Response {
        jsonrpc: String,
        id: Option<Value>,
        #[serde(default, deserialize_with = "present")]
        result: Option<Value>,
        #[serde(default, deserialize_with = "present")]
        error: Option<Failure>,
    }
    let Ok(reply) = serde_json::from_slice::<Response>(bytes) else { return false };
    if reply.jsonrpc != "2.0" || reply.result.is_some() == reply.error.is_some() {
        return false;
    }
    match reply.id {
        Some(value) => rpc_id(value).is_some(),
        None => reply.error.is_some(),
    }
}

// Even an unsupported method must not smuggle a second _meta past version negotiation.
fn parameters<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    #[derive(Deserialize)]
    struct Params {
        #[serde(rename = "_meta")]
        meta: Option<Map<String, Value>>,
        #[serde(flatten)]
        fields: Map<String, Value>,
    }
    let Some(Params { meta, mut fields }) = Option::<Params>::deserialize(d)? else { return Ok(Value::Null) };
    if let Some(meta) = meta {
        fields.insert("_meta".into(), Value::Object(meta));
    }
    Ok(Value::Object(fields))
}

fn parse(bytes: &[u8]) -> Result<Message, Reply> {
    let invalid = |id| Reply::error(id, -32600, "Invalid request: unrecognized JSON-RPC message");
    let mut message: Message = match serde_json::from_slice(bytes) {
        Ok(m) => m,
        Err(e) if !e.is_data() => return Err(Reply::error(None, -32700, format!("Parse error: {e}"))),
        Err(_) => {
            // Recover only the id for a refusal. A response cannot answer anything on a stateless endpoint.
            let Ok(body) = serde_json::from_slice::<Value>(bytes) else {
                return Err(Reply::error(None, -32700, "Parse error: unrecognized JSON-RPC message"));
            };
            if body.is_object() && body.get("method").is_none() && response(bytes) {
                return Err(Reply::error(None, -32600, "stateless server does not accept JSON-RPC responses"));
            }
            return Err(invalid(body.get("id").cloned().and_then(rpc_id).as_ref()));
        }
    };
    if let Some(value) = message.id {
        message.id = Some(rpc_id(value).ok_or_else(|| invalid(None))?);
    }
    if message.jsonrpc != "2.0" || message.extra.contains_key("result") || message.extra.contains_key("error") {
        return Err(invalid(message.id.as_ref()));
    }
    Ok(message)
}

#[derive(Deserialize)]
struct Call {
    name: String,
    #[serde(default)]
    arguments: Map<String, Value>,
    #[serde(rename = "inputResponses")]
    _responses: Option<Map<String, Value>>,
    #[serde(rename = "requestState")]
    _state: Option<String>,
}

fn call(bytes: &[u8], params: Value) -> Result<Call, Value> {
    // Check the original params too. Repeated name or arguments must not select a handler.
    #[derive(Deserialize)]
    struct Request {
        params: Call,
    }
    let mut fields = ["arguments", "inputResponses", "requestState"].into_iter();
    let detail = if params.is_null() {
        Some("missing params object for tools/call".to_string())
    } else if let Some(field) = fields.find(|key| params.get(*key).is_some_and(Value::is_null)) {
        Some(format!("null value not allowed for field `{field}`"))
    } else if let Ok(request) = serde_json::from_slice::<Request>(bytes) {
        return Ok(request.params);
    } else {
        serde_json::from_value::<Call>(params).err().map(|e| e.to_string())
    };
    let mut error = json!({"code":-32602,"message":"invalid parameters for tools/call"});
    if let Some(detail) = detail {
        error["data"] = json!({"detail":detail});
    }
    Err(error)
}

pub(crate) fn size(bytes: &[u8]) -> Result<(), ApiError> {
    if bytes.len() > LIMIT {
        return Err(ApiError::new(ErrorCode::TooLarge, "That is too much for one request."));
    }
    Ok(())
}

/// The host gets only a resolved operation and its arguments, never a command or identity from the wire.
pub(crate) struct Invocation {
    pub row: Row,
    pub arguments: Value,
    id: Value,
    modern: bool,
}

impl Invocation {
    pub(crate) fn finish(self, result: Result<Value, ApiError>, number: Number) -> Reply {
        let result = result.map_err(|error| ApiError { request: Some(number), ..error });
        Reply::result(&self.id, self.modern, json!(mcp_tools::answer(self.row, result)))
    }
}

/// Every request except a valid tool call has a complete reply before dispatch.
pub(crate) fn prepare(scope: Scope, method: &str, headers: &Value, bytes: &[u8]) -> Result<Invocation, Reply> {
    if method != "POST" {
        return Err(Reply::plain(405, "Method Not Allowed"));
    }
    let accept = headers["accept"].as_str().unwrap_or_default();
    if !accepts(accept, JSON) || !accepts(accept, "text/event-stream") {
        return Err(Reply::plain(
            406,
            "Not Acceptable: Client must accept both application/json and text/event-stream",
        ));
    }
    let content = headers["content-type"].as_str().unwrap_or_default();
    if !content.split(';').next().is_some_and(|v| v.trim().eq_ignore_ascii_case(JSON)) {
        return Err(Reply::plain(415, "Unsupported Media Type: Content-Type must be application/json"));
    }
    let Message { id, method, params, .. } = parse(bytes)?;
    let method = method.as_str();
    let mode = negotiate::check(headers, id.as_ref(), method, &params)?;
    // Notifications never execute tools, even if they name one.
    let Some(id) = id else { return Err(Reply::plain(202, "")) };
    let result = match method {
        "initialize" if negotiate::initial(&params) => negotiate::initialize(&params),
        "server/discover" if params.is_object() => {
            return Err(Reply::rpc(200, Some(&id), "result", negotiate::discover()));
        }
        "ping" if !mode.modern => json!({}),
        "tools/list" => json!(mcp_tools::catalogue(scope)),
        "tools/call" => {
            let status = if mode.missing_caps { 400 } else { 200 };
            let invalid = |error| Reply::rpc(status, Some(&id), "error", error);
            let call = call(bytes, params).map_err(invalid)?;
            let row = mcp_tools::resolve(scope, &call.name).map_err(|error| invalid(json!(error)))?;
            return Ok(Invocation { row, arguments: Value::Object(call.arguments), id, modern: mode.modern });
        }
        _ => {
            return Err(Reply::rpc(
                if mode.negotiated { 404 } else { 200 },
                Some(&id),
                "error",
                json!({"code":-32601,"message":method}),
            ));
        }
    };
    Err(Reply::result(&id, mode.modern, result))
}

fn fixture(
    scope: Scope,
    method: &str,
    headers: &Value,
    bytes: &[u8],
    run: impl FnOnce(Row, Value) -> Result<Value, ApiError>,
) -> Reply {
    // The native probes replace their varying log numbers with this fixed fixture number.
    let number = Number::of(0);
    if let Err(error) = size(bytes) {
        return Reply::refused(error, number);
    }
    let mut call = match prepare(scope, method, headers, bytes) {
        Ok(call) => call,
        Err(reply) => return reply,
    };
    let result = run(call.row, call.arguments.take());
    call.finish(result, number)
}

/// Local fixture: a synthetic public version answer and anonymous refusals. No object binding.
#[wasm_bindgen]
pub fn mcp_wire(workspace: bool, method: &str, headers: &str, body: &[u8]) -> Result<String, JsError> {
    let scope = if workspace { Scope::Workspace } else { Scope::Server };
    let response = fixture(scope, method, &serde_json::from_str(headers)?, body, |row, input| {
        if row.id != "server.info" {
            return Err(identity::way_in(
                identity::sign_in_first(),
                Some("https://moot.example".into()),
                workspace.then_some("test"),
            ));
        }
        input::fields(&row, input)?;
        Ok(json!(ServerInfo {
            version: VERSION.into(),
            needs_setup: false,
            open_url: None,
            provider: None,
            demo: None
        }))
    });
    Ok(serde_json::to_string(&response)?)
}

/// A fixed synthetic operation: the file id must survive both arguments and the response, independently of the RPC id.
#[wasm_bindgen]
pub fn mcp_file_case() -> String {
    let headers = json!({"content-type": JSON, "accept": "application/json, text/event-stream"});
    let body = br#"{"jsonrpc":"2.0","id":-9223372036854775808,"method":"tools/call",
        "params":{"name":"file_download","arguments":{"file_id":9223372036854775807,"inline":true}}}"#;
    fixture(Scope::Workspace, "POST", &headers, body, |row, args| {
        let file: moot_api::DownloadFile = input::read(Value::Object(input::fields(&row, args)?))?;
        Ok(json!({
            "file": {"id":file.file_id, "type":"image/png"},
            "content": file.inline.then_some("AAECAw=="), "content_is_base64": true
        }))
    })
    .body
}
