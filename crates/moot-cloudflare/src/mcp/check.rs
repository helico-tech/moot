use super::*;
use moot_api::ServerInfo;
use moot_server::{VERSION, identity, input};
use wasm_bindgen::prelude::*;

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
