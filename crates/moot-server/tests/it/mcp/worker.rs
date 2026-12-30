//! Native responses and synthetic results for the same calls in workerd.
use super::*;
use moot_api::{ApiError, ErrorCode, Number, OPS, STEPS, Scope, Time};
use rmcp::model::{CallToolResult, ContentBlock};

#[tokio::test]
#[ignore = "just test-cloudflare compares the two catalogues and the answers to these calls"]
async fn tools() {
    let server = TestServer::start().await;
    let mut fixtures = Vec::new();
    for (path, scope) in [("/mcp", Scope::Server), ("/test/mcp", Scope::Workspace)] {
        let start = ClientLifecycleMode::Discover { preferred_versions: vec![ProtocolVersion::LATEST] };
        let client = connect_as(&server.nobody(), path, start).await;
        let list = client.list_tools(None).await.unwrap();
        let instructions = client.peer_info().unwrap().instructions.clone().unwrap();
        let mut calls = Vec::new();
        let mut expected = Vec::new();
        let mut absent = vec!["unknown_tool".to_string(), "server.info".to_string()];
        absent.extend(STEPS.iter().map(|step| step.id.replace('.', "_")));
        for op in OPS {
            if op.scope != scope && op.id != "server.info" {
                absent.push(op.tool.to_string());
                continue;
            }
            // Only file.download may split off a content block. Without inline, even it is structured.
            let output = if op.id == "file.download" {
                json!({"file": {"type": "image/jpeg"}, "content": null, "content_is_base64": false})
            } else {
                json!({"id": 7, "content": "text"})
            };
            calls.push(json!([op.tool, {"Ok": output}]));
            expected.push(json!([op.id, CallToolResult::structured(output)]));
        }
        // Ask the native service about every wrong-scope name and every browser step.
        for name in absent {
            let answer = client.call_tool(CallToolRequestParams::new(name.clone())).await;
            let Err(ServiceError::McpError(error)) = answer else { panic!("{name}: {answer:?}") };
            assert_eq!(error.code, rmcp::model::ErrorCode::INVALID_PARAMS);
            calls.push(json!([name, {"Ok": {}}]));
            expected.push(json!(error));
        }
        if scope == Scope::Workspace {
            for code in ErrorCode::ALL {
                let mut error = ApiError::new(code, "Not now.").at("file_id");
                error.request = Some(Number::of(17));
                if code == ErrorCode::NeedsPerson {
                    error.question = Some("not-a-real-question".into());
                    error.open_url = Some("https://moot.example/allow".into());
                    error.expires_at = Some(Time(1234567890000));
                } else if code == ErrorCode::RateLimited {
                    error.retry_after = Some(12);
                }
                calls.push(json!(["file_download", {"Err": error}]));
                expected.push(json!(["file.download", CallToolResult::structured_error(json!(ErrorBody { error }))]));
            }
            for (kind, base64, image) in [
                ("text/plain", false, false),
                ("application/pdf", true, false),
                ("image/svg+xml", true, false),
                ("image/png", false, false),
                ("image/png", true, true),
                ("image/jpeg", true, true),
                ("image/gif", true, true),
                ("image/webp", true, true),
            ] {
                let content = if base64 { "AAECAw==" } else { "one\n\"two\" 🚲" };
                let mut output = json!({"file": {"type": kind}, "content": content, "content_is_base64": base64,
                    "download_url": "https://moot.example/test/files/7/fixture"});
                calls.push(json!(["file_download", {"Ok": output}]));
                output["content"] = Value::Null;
                let file = if image { ContentBlock::image(content, kind) } else { ContentBlock::text(content) };
                let answer = CallToolResult::success(vec![ContentBlock::text(output.to_string()), file]);
                expected.push(json!(["file.download", answer]));
            }
        }
        fixtures.push(json!({"workspace": scope == Scope::Workspace, "calls": calls,
            "expected": {"instructions": instructions, "catalogue": list, "answers": expected}}));
    }
    std::fs::write("../../target/check-worker/mcp.json", serde_json::to_vec(&fixtures).unwrap()).unwrap();
}
