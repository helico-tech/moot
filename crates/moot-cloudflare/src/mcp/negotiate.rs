//! The version is negotiated afresh on each POST. There is no session to look up.
use super::Reply;
use moot_server::{VERSION, mcp_tools::INSTRUCTIONS};
use serde_json::{Value, json};

const LAST_INIT: &str = "2025-11-25";
const LATEST: &str = "2026-07-28";
const SUPPORTED: [&str; 5] = ["2024-11-05", "2025-03-26", "2025-06-18", LAST_INIT, LATEST];
const PROTOCOL: &str = "io.modelcontextprotocol/protocolVersion";
const CAPS: &str = "io.modelcontextprotocol/clientCapabilities";

fn capabilities(value: &Value) -> bool {
    let object = |v: &Value| v.is_null() || v.is_object();
    let flag = |v: &Value| v.is_null() || v.is_boolean();
    let settings = |v: &Value| v.is_null() || v.as_object().is_some_and(|map| map.values().all(Value::is_object));
    let sampling = &value["sampling"];
    let ask = &value["elicitation"];
    value.is_object()
        && settings(&value["extensions"])
        && settings(&value["experimental"])
        && object(&value["roots"])
        && flag(&value["roots"]["listChanged"])
        && object(sampling)
        && object(&sampling["tools"])
        && object(&sampling["context"])
        && object(ask)
        && object(&ask["form"])
        && flag(&ask["form"]["schemaValidation"])
        && object(&ask["url"])
}

pub(super) fn initial(params: &Value) -> bool {
    params["protocolVersion"].is_string()
        && params["clientInfo"]["name"].is_string()
        && params["clientInfo"]["version"].is_string()
        && capabilities(&params["capabilities"])
}

pub(super) fn initialize(params: &Value) -> Value {
    let version =
        params["protocolVersion"].as_str().filter(|v| SUPPORTED.contains(v) && *v != LATEST).unwrap_or(LAST_INIT);
    json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"moot","version":VERSION},"instructions":INSTRUCTIONS})
}

pub(super) fn discover() -> Value {
    json!({"resultType":"complete","supportedVersions":SUPPORTED,"capabilities":{"tools":{}},
        "instructions":INSTRUCTIONS,"ttlMs":0,"cacheScope":"private",
        "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"moot","version":VERSION}}})
}

// Fetch joins repeated fields with a comma. A joined singleton must never select a method or a tool.
fn repeated(value: Option<&str>) -> bool {
    value.is_some_and(|s| s.contains(','))
}

fn standard(headers: &Value, method: &str, params: &Value, init: bool) -> Result<(), String> {
    let supplied = headers["mcp-method"].as_str();
    if repeated(supplied) {
        return Err(if init {
            "multiple Mcp-Method header values supplied; initialize requires exactly one"
        } else {
            "duplicate Mcp-Method header"
        }
        .into());
    }
    match supplied {
        None if !init => return Err("missing required Mcp-Method header".into()),
        Some(value) if value != method => {
            return Err(format!("Mcp-Method header `{value}` does not match body method `{method}`"));
        }
        _ => {}
    }
    let name = match method {
        "tools/call" | "prompts/get" => params["name"].as_str(),
        "resources/read" | "resources/subscribe" | "resources/unsubscribe" => params["uri"].as_str(),
        "tasks/get" | "tasks/update" | "tasks/cancel" => params["taskId"].as_str(),
        _ => None,
    };
    if let Some(name) = name {
        let supplied = headers["mcp-name"].as_str();
        if repeated(supplied) {
            return Err("duplicate Mcp-Name header".into());
        }
        let value = supplied.ok_or_else(|| format!("missing required Mcp-Name header for `{method}`"))?;
        let value = moot_server::mcp_tools::header_name(value).ok_or("Mcp-Name header is not valid Base64")?;
        if value != name {
            return Err(format!("Mcp-Name header `{value}` does not match body value `{name}`"));
        }
    }
    Ok(())
}

// A version in _meta selects negotiated HTTP errors even for an older result format.
#[derive(Default)]
pub(super) struct Mode {
    pub modern: bool,
    pub negotiated: bool,
    pub missing_caps: bool,
}

/// Legacy clients send neither standard headers nor per-request metadata. A modern header is checked
/// against the body before any method is selected. Client information is optional, capabilities are not.
pub(super) fn check(headers: &Value, id: Option<&Value>, method: &str, params: &Value) -> Result<Mode, Reply> {
    let header = headers["mcp-protocol-version"].as_str();
    let mismatch = |message: String| Reply::error(id, -32020, message);
    if repeated(header) {
        return Err(mismatch("duplicate MCP-Protocol-Version header".into()));
    }
    if repeated(headers["mcp-session-id"].as_str()) {
        let mut reply = Reply::plain(400, "Bad Request: duplicate Mcp-Session-Id header");
        reply.kind = Some("text/plain; charset=utf-8");
        return Err(reply);
    }
    let init = id.is_some() && method == "initialize" && initial(params);
    let meta = &params["_meta"];
    let version = id.and_then(|_| meta[PROTOCOL].as_str());
    let modern = header.is_some_and(|h| h >= LATEST);
    if let Some(h) = header {
        if init {
            let requested = params["protocolVersion"].as_str().unwrap_or_default();
            if requested != h {
                return Err(Reply::error(
                    id,
                    -32600,
                    format!(
                        "Invalid Request: MCP-Protocol-Version header ({h}) does not match initialize params.protocolVersion ({requested})"
                    ),
                ));
            }
        } else if version.is_none() && !SUPPORTED.contains(&h) {
            return Err(Reply::plain(400, format!("Bad Request: Unsupported MCP-Protocol-Version: {h}")));
        }
        if modern {
            standard(headers, method, params, init).map_err(mismatch)?;
        }
    }
    if init || id.is_none() {
        return Ok(Mode::default());
    }
    let missing = "request _meta is missing or has malformed required fields";
    let caps = capabilities(&meta[CAPS]);
    let Some(v) = version else {
        if modern || method == "server/discover" && params.is_object() {
            let fields = if caps { PROTOCOL.to_string() } else { format!("{PROTOCOL}, {CAPS}") };
            return Err(Reply::error(id, -32602, format!("Invalid params: {missing}: {fields}")));
        }
        return Ok(Mode::default());
    };
    let h =
        header.ok_or_else(|| mismatch("request _meta protocolVersion requires MCP-Protocol-Version header".into()))?;
    if h != v {
        return Err(mismatch(format!(
            "MCP-Protocol-Version header ({h}) does not match request _meta protocolVersion ({v})"
        )));
    }
    if !SUPPORTED.contains(&v) {
        return Err(Reply::rpc(
            400,
            id,
            "error",
            json!({"code":-32022,"message":"Unsupported protocol version",
            "data":{"requested":v,"supported":SUPPORTED}}),
        ));
    }
    if (modern || method == "server/discover") && !caps {
        return Err(Reply::error(id, -32602, format!("{missing}: {CAPS}")));
    }
    Ok(Mode { modern, negotiated: true, missing_caps: !caps })
}
