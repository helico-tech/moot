//! Capture the stateless native endpoint over loopback, not just its result models.
use super::*;

const LATEST: &str = "2026-07-28";
const OLD: &str = "2025-06-18";
const VERSION: &str = "mcp-protocol-version";
const METHOD: &str = "mcp-method";
const NAME: &str = "mcp-name";
const META: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT: &str = "io.modelcontextprotocol/clientInfo";
const CAPS: &str = "io.modelcontextprotocol/clientCapabilities";
const ACCEPT: &str = "application/json, text/event-stream";

fn rpc(method: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":9007199254740993_i64, "method":method, "params":{}})
}

fn modern(mut body: Value) -> Value {
    body["params"]["_meta"] = json!({META:LATEST, CLIENT:{"name":"test","version":"1"}, CAPS:{}});
    body
}

fn call(name: &str) -> Value {
    let mut body = rpc("tools/call");
    body["params"] = json!({"name":name});
    body
}

type Headers = Vec<(&'static str, &'static str)>;

fn probes() -> Vec<(String, &'static str, String, Headers)> {
    let mut cases = Vec::new();
    let mut post = |label: &str, body: Value, headers: Headers| {
        cases.push((label.to_string(), "POST", body.to_string(), headers));
    };
    for version in ["2024-11-05", "2025-03-26", OLD, "2025-11-25", LATEST, "2099-01-01", "bogus"] {
        let mut init = hello();
        init["params"]["protocolVersion"] = json!(version);
        post(&format!("initialize {version}"), init.clone(), vec![]);
        post(&format!("match {version}"), init, vec![(VERSION, version)]);
    }
    post("init conflict", hello(), vec![(VERSION, LATEST)]);
    post("legacy init contradictory method", hello(), vec![(VERSION, OLD), (METHOD, "ping")]);
    post("missing init fields", rpc("initialize"), vec![]);
    let mut init = hello();
    init["params"]["protocolVersion"] = json!(LATEST);
    for (label, methods) in
        [("wrong", vec!["ping"]), ("duplicate", vec!["initialize", "ping"]), ("matching", vec!["initialize"])]
    {
        let mut headers = vec![(VERSION, LATEST)];
        headers.extend(methods.into_iter().map(|m| (METHOD, m)));
        post(&format!("modern init {label}"), init.clone(), headers);
    }

    for method in
        ["server/discover", "ping", "tools/list", "unsupported", "resources/list", "notifications/initialized"]
    {
        let mut body = rpc(method);
        if method.starts_with("notifications/") {
            body.as_object_mut().unwrap().remove("id");
        }
        let headers = vec![(VERSION, LATEST), (METHOD, method)];
        post(method, body.clone(), vec![]);
        post(&format!("bare {method}"), body.clone(), headers.clone());
        post(&format!("modern {method}"), modern(body.clone()), headers);
        post(&format!("no method {method}"), modern(body.clone()), vec![(VERSION, LATEST)]);
        post(&format!("no headers {method}"), modern(body), vec![]);
    }
    for method in ["prompts/get", "resources/read"] {
        let mut body = modern(rpc(method));
        body["params"]["name"] = json!("missing");
        body["params"]["uri"] = json!("test://example");
        post(method, body, vec![(VERSION, LATEST), (METHOD, method)]);
    }
    for v in [OLD, "2099-01-01"] {
        let mut body = modern(rpc("server/discover"));
        body["params"]["_meta"][META] = json!(v);
        post(&format!("discover {v}"), body, vec![(VERSION, v), (METHOD, "server/discover")]);
    }
    post("discover no params", json!({"jsonrpc":"2.0","id":1,"method":"server/discover"}), vec![]);

    let all = vec![(VERSION, LATEST), (METHOD, "tools/call"), (NAME, "server_info")];
    let info = call("server_info");
    let new = modern(info.clone());
    for (label, headers) in [
        ("all", all.clone()),
        ("no method", vec![(VERSION, LATEST), (NAME, "server_info")]),
        ("no name", vec![(VERSION, LATEST), (METHOD, "tools/call")]),
        ("no version", all[1..].to_vec()),
        ("no headers", vec![]),
        ("only version", vec![(VERSION, LATEST)]),
        ("wrong version", vec![(VERSION, OLD), (METHOD, "tools/call"), (NAME, "server_info")]),
        ("wrong method", vec![(VERSION, LATEST), (METHOD, "ping"), (NAME, "server_info")]),
        ("wrong name", vec![(VERSION, LATEST), (METHOD, "tools/call"), (NAME, "message_send")]),
        ("contradictory", vec![(METHOD, "ping"), (NAME, "message_send")]),
        ("old contradictory", vec![(VERSION, OLD), (METHOD, "ping"), (NAME, "message_send")]),
        ("double name", [all.clone(), vec![(NAME, "server_info")]].concat()),
        ("wrong name last", [all.clone(), vec![(NAME, "message_list")]].concat()),
        ("wrong name first", [vec![(NAME, "message_list")], all.clone()].concat()),
        ("wrong method first", [vec![(METHOD, "ping")], all.clone()].concat()),
        (
            "old duplicates",
            vec![(VERSION, OLD), (METHOD, "tools/call"), (METHOD, "ping"), (NAME, "fake"), (NAME, "server_info")],
        ),
        ("double method", [all.clone(), vec![(METHOD, "ping")]].concat()),
        ("double version", [all.clone(), vec![(VERSION, LATEST)]].concat()),
        ("double session", vec![("mcp-session-id", "one"), ("mcp-session-id", "two")]),
        ("unsupported", vec![(VERSION, "2099-01-01"), (METHOD, "tools/call"), (NAME, "server_info")]),
    ] {
        post(&format!("meta {label}"), new.clone(), headers.clone());
        post(&format!("legacy {label}"), info.clone(), headers);
    }
    for (label, meta) in [
        ("empty", json!({})),
        ("version", json!({META:LATEST})),
        ("client", json!({CLIENT:{},CAPS:{}})),
        ("bad client", json!({META:LATEST,CLIENT:{},CAPS:{}})),
        ("optional client", json!({META:LATEST,CAPS:{}})),
        ("bad roots", json!({META:LATEST,CAPS:{"roots":{"listChanged":1}}})),
        ("bad caps", json!({META:LATEST,CLIENT:{"name":"test","version":"1"},CAPS:123})),
        ("bad version", json!({META:1})),
        ("invalid", json!("bad")),
        ("old", json!({META:OLD,CLIENT:{"name":"test","version":"1"},CAPS:{}})),
        ("future", json!({META:"2099-01-01",CLIENT:{"name":"test","version":"1"},CAPS:{}})),
    ] {
        let mut body = new.clone();
        body["params"]["_meta"] = meta;
        let v = body["params"]["_meta"][META].as_str().unwrap_or_default();
        let mut headers = all.clone();
        if v == OLD {
            headers[0].1 = OLD;
        } else if v == "2099-01-01" {
            headers[0].1 = "2099-01-01";
        }
        post(&format!("metadata {label}"), body, headers);
    }
    for name in ["unknown", "message_list", "account_show", "push_keep"] {
        post(name, call(name), vec![]);
        post(
            &format!("modern {name}"),
            modern(call(name)),
            vec![(VERSION, LATEST), (METHOD, "tools/call"), (NAME, name)],
        );
    }
    for (label, params) in [
        ("invalid input", json!({"name":"server_info","arguments":{"wrong":7}})),
        ("null arguments", json!({"name":"server_info","arguments":null})),
        ("array arguments", json!({"name":"server_info","arguments":[]})),
        ("bad input responses", json!({"name":"server_info","inputResponses":true})),
        ("bad state", json!({"name":"server_info","requestState":false})),
        ("missing name", json!({})),
        ("bad name", json!({"name":42})),
        ("forged principal", json!({"name":"server_info","principal":{"Session":1},"command":"Call","approved":true})),
    ] {
        let mut body = rpc("tools/call");
        body["params"] = params;
        post(label, body.clone(), vec![]);
        post(&format!("modern {label}"), modern(body), all.clone());
    }
    let mut notification = info.clone();
    notification.as_object_mut().unwrap().remove("id");
    post("a call without an id", notification.clone(), vec![]);
    post("modern notification", modern(notification.clone()), all.clone());
    post("notification without name header", modern(notification), all[..2].to_vec());
    let mut forged = call("message_list");
    forged["principal"] = json!("Admin");
    forged["command"] = json!("Call");
    post("private fields cannot grant access", forged, vec![("x-moot-user", "1")]);
    for (label, id) in [
        ("largest", json!(i64::MAX)),
        ("smallest", json!(i64::MIN)),
        ("unsigned", json!(u64::MAX)),
        ("boolean", json!(false)),
        ("string", json!("opaque-🚲")),
        ("fractional", json!(1.5)),
        ("null", Value::Null),
    ] {
        let mut body = rpc("ping");
        body["id"] = id;
        post(&format!("id {label}"), body, vec![]);
    }
    for (label, body) in [
        ("response", json!({"jsonrpc":"2.0","id":1,"result":{}})),
        ("empty object", json!({})),
        ("batch", json!([rpc("ping")])),
        ("version missing", json!({"id":1,"method":"ping"})),
        ("wrong jsonrpc", json!({"jsonrpc":"1.0","id":1,"method":"ping"})),
        ("request with result", json!({"jsonrpc":"2.0","id":1,"method":"ping","result":null})),
        ("request with error", json!({"jsonrpc":"2.0","id":1,"method":"ping","error":{}})),
        ("error response", json!({"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"test"}})),
        ("params array", json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":[]})),
        ("missing params", json!({"jsonrpc":"2.0","id":1,"method":"tools/call"})),
        ("not a method", json!({"jsonrpc":"2.0","id":1,"method":7})),
    ] {
        post(label, body, vec![]);
    }
    for accept in [
        "*/*",
        "application/json",
        "application/json, text/event-stream;q=0",
        "application/json;q=0.1, TEXT/EVENT-STREAM",
        "text/event-stream;note=\"a,application/json,b\"",
        "application/json, text/event-stream;q=bad",
    ] {
        post(accept, rpc("ping"), vec![("accept", accept)]);
    }
    post("no content type", rpc("ping"), vec![("content-type", "")]);
    post("text", rpc("ping"), vec![("content-type", "text/plain")]);
    post("charset", rpc("ping"), vec![("content-type", "Application/JSON; charset=utf-8")]);
    post("split accept", rpc("ping"), vec![("accept", "application/json"), ("accept", "text/event-stream")]);
    post("disabled json", rpc("ping"), vec![("accept", "application/json; q=0.000, text/event-stream")]);
    for method in ["GET", "HEAD", "PUT", "DELETE", "OPTIONS"] {
        cases.push((method.into(), method, String::new(), vec![]));
    }
    for bad in [
        "",
        "{",
        "not json",
        "null",
        "{} {}",
        r#"{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"server_info","arguments":{},"arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"server_info","arguments":{"key":1,"key":2}}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"server_info"},"params":{"name":"server_info"}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}{}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"ping","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"message_list","name":"server_info"}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"server_info","_meta":{},"_meta":{}}}"#,
    ] {
        cases.push((format!("malformed {bad}"), "POST", bad.into(), vec![]));
    }
    for size in [256 * 1024, 256 * 1024 + 1] {
        let mut body = rpc("ping").to_string();
        body.push_str(&" ".repeat(size - body.len()));
        cases.push((format!("size {size}"), "POST", body, vec![]));
    }
    cases
}

#[tokio::test]
#[ignore = "just test-cloudflare compares the Worker wire adapter with these native responses"]
async fn responses() {
    let server = TestServer::start().await;
    let client = server.nobody();
    let mut responses = Vec::new();
    for (label, method, body, mut headers) in probes() {
        if !headers.iter().any(|(k, _)| *k == "accept") {
            headers.push(("accept", ACCEPT));
        }
        if !headers.iter().any(|(k, _)| *k == "content-type") {
            headers.push(("content-type", "application/json"));
        }
        headers.retain(|(_, value)| !value.is_empty());
        for workspace in [false, true] {
            let mut req = client.request(method.parse().unwrap(), if workspace { "/test/mcp" } else { "/mcp" });
            for (key, value) in &headers {
                req = req.header(*key, *value);
            }
            let answer = client.raw(req.body(body.clone())).await;
            let status = answer.status().as_u16();
            let header = |k| answer.headers().get(k).map(|h| h.to_str().unwrap().to_string());
            let (kind, allow) = (header("content-type"), header("allow"));
            assert!(answer.headers().get("mcp-session-id").is_none());
            // Only the loopback address and generated request number vary per run. Replace both
            // in the text block as well as in structuredContent without reserializing either.
            let mut text = answer
                .text()
                .await
                .unwrap()
                .replace(&format!("http://localhost:{}", server.addr.port()), "https://moot.example");
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                let request = value
                    .pointer("/result/structuredContent/error/request")
                    .or_else(|| value.pointer("/error/request"));
                if let Some(number) = request.and_then(Value::as_str) {
                    assert!(moot_api::Number::read(number).is_some());
                    text = text.replace(number, "00000000");
                }
            }
            responses.push(json!({
                "label": label,
                "request": {"workspace":workspace, "method":method, "headers":headers, "body":body},
                "expected": {"status":status, "kind":kind, "allow":allow, "body":text}
            }));
        }
    }
    std::fs::write("../../target/check-worker/mcp-wire.json", serde_json::to_vec(&responses).unwrap()).unwrap();
}
