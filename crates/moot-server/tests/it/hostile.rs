//! Junk never breaks the server. Nothing here names an operation: the table, its schemas and `samples.rs` drive it.

use std::time::Duration;

use axum::http::Method;
use moot_api::{ErrorBody, OPS, STEPS};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::contract::doc;
use crate::hooks;
use crate::samples::sample;
use crate::server::{Client, TestServer};
use crate::signing_in::come_in;

const JSON: &str = "application/json";

/// As the whole body.
fn bodies() -> Vec<Vec<u8>> {
    let mut all: Vec<Vec<u8>> = ["", "null", "[]", "1", "{"].map(|s| s.into()).into();
    all.push(b"{\"\xff\xfe\": 1}".into());
    all.push([b"[".repeat(10_000), b"]".repeat(10_000)].concat());
    all.push(b"a".repeat(2_000_000));
    all
}

/// In the place of one field, as it stands in the JSON.
fn values() -> Vec<String> {
    let mut all: Vec<String> = [
        "null",
        "true",
        "-1",
        "0",
        "9223372036854775807",
        "1e400",
        r#""""#,
        r#""\u0000""#,
        r#""\ud800""#,
        r#""\u202e""#,
        r#""' OR 1=1 --""#,
        r#""\" NEAR( *""#,
        r#""../../etc/passwd""#,
        "[]",
        "{}",
    ]
    .map(String::from)
    .into();
    all.push(format!("\"{}\"", "a".repeat(1_000_000)));
    all
}

/// The answer must be a 200, or a 4xx with a code of the contract. A 429 would hide what the input does.
fn check(what: &str, status: u16, body: &[u8]) {
    let text = String::from_utf8_lossy(body);
    let fine = match status {
        200 => serde_json::from_slice::<Value>(body).is_ok_and(|body| body.is_object()),
        429 => false,
        400..500 => serde_json::from_slice(body).is_ok_and(|ErrorBody { error }| error.code.status() == status),
        _ => false,
    };
    assert!(fine, "{what}: {status} {text}");
}

async fn send(client: &Client, id: &str, kind: &str, body: impl Into<reqwest::Body>, what: &str) -> u16 {
    let request = client.request(Method::POST, &client.path(id)).header("content-type", kind).body(body);
    let res = request.send().await.unwrap_or_else(|e| panic!("{id} with {what}: the connection broke: {e:?}"));
    let status = res.status().as_u16();
    check(&format!("{id} with {what}"), status, &res.bytes().await.unwrap());
    status
}

#[tokio::test]
async fn junk_gets_an_answer() {
    let s = TestServer::start().await;
    let mut olga = s.owner().keeping(); // thousands of calls: a connection for each would use up the ports of the machine
    let mut stream = olga.events().await;
    let all = OPS.iter().map(|op| (op.id, op.input_schema()));
    for (id, schema) in all.chain(STEPS.iter().map(|step| (step.id, step.input_schema()))) {
        for body in bodies() {
            let what = format!("the body {:?}", String::from_utf8_lossy(&body[..body.len().min(20)]));
            if [200, 403].contains(&send(&olga, id, JSON, body, &what).await) {
                // What works may have signed her out, and then all that follows is a 401. And a session can have 5 questions.
                olga = olga.with_session().await;
            }
        }

        let sample = sample(id);
        let known = schema.get("properties").and_then(Value::as_object).into_iter().flat_map(|all| all.keys());
        for field in known.map(String::as_str).chain(["no_such_field"]) {
            for value in values() {
                let mut input = sample.clone();
                input[field] = json!("HERE");
                let body = input.to_string().replace("\"HERE\"", &value);
                let what = format!("{field}: {}", &value[..value.len().min(30)]);
                let status = send(&olga, id, JSON, body, &what).await;
                // `null` is a field left out.
                assert!(status != 200 || field != "no_such_field" || value == "null", "{} took {what}", id);
                if [200, 403].contains(&status) {
                    olga = olga.with_session().await;
                }
            }
        }

        assert_eq!(send(&olga, id, "text/plain", sample.to_string(), "text/plain").await, 400);
        for length in [1, 1000] {
            wrong_length(&olga, id, length).await;
        }
    }

    let (path, _) = hooks::incoming(&olga, json!("general")).await;
    for body in bodies() {
        let start = String::from_utf8_lossy(&body[..body.len().min(20)]).to_string();
        let e = hooks::post(&s, &path, body).await.unwrap_err();
        assert!([400, 413].contains(&e.status), "a webhook with {start}: {e:?}");
    }

    // No lock and no writer died.
    olga.call("message.send", json!({"channel": "general", "text": "still here"})).await;
    stream.until(|e| e["data"]["message"]["text"] == "still here").await;
}

/// The empty object with a `Content-Length` that is not its own, by hand: no client library sends that.
async fn wrong_length(client: &Client, id: &str, length: usize) {
    let mut tcp = TcpStream::connect(client.addr).await.unwrap();
    let cookie = client.header("cookie");
    let head = format!(
        "POST {} HTTP/1.1\r\nhost: {}\r\ncookie: {cookie}\r\nsec-fetch-site: same-origin\r\n\
         content-type: {JSON}\r\ncontent-length: {length}\r\n\r\n{{}}",
        client.path(id),
        client.addr
    );
    tcp.write_all(head.as_bytes()).await.unwrap();
    tcp.shutdown().await.unwrap();
    let mut answer = Vec::new();
    timeout(Duration::from_secs(2), tcp.read_to_end(&mut answer)).await.expect("it waits for more").unwrap();

    let answer = String::from_utf8(answer).unwrap();
    let what = format!("{id} with content-length {length}");
    let (head, rest) = answer.split_once("\r\n\r\n").unwrap_or_else(|| panic!("{what}: {answer:?}"));
    let field = |name: &str| head.lines().find_map(|line| line.strip_prefix(name)).unwrap().parse::<usize>().unwrap();
    // What stands behind the first answer is about the bytes that were too many.
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    check(&what, status, &rest.as_bytes()[..field("content-length: ")]);
    assert_eq!(status, 400, "{what}: {answer}");
}

/// The strings of testing.md, section 9.2: what tries to run in the page of whoever reads it.
pub fn scripts() -> Vec<String> {
    let page = doc("design/testing.md");
    let block = page.split("### 9.2").nth(1).unwrap().split("```").nth(1).unwrap();
    let all = block.lines().flat_map(|line| line.split("  ")).map(str::trim).filter(|text| !text.is_empty());
    let all: Vec<_> = all.map(|text| text.replace("\\u202E", "\u{202e}").replace("\\u0000", "\0")).collect();
    assert_eq!(all.len(), 14, "{all:?}");
    all
}

/// The server neither runs nor changes them: they come back as typed, and the web app shows them so (`E1-11`).
#[tokio::test]
async fn text_that_tries_to_run_is_text() {
    let s = TestServer::start().await;
    let olga = s.owner();
    let refused = async |id: &str, input: Value, field: &str| {
        let e = olga.fails(id, input.clone()).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some(field)), "{input}");
    };
    let (hook, _) = hooks::incoming(&olga, json!("general")).await;
    for text in scripts() {
        // One that cannot be seen is left out, and in a name so is one that turns the text round.
        let seen = text.replace('\0', "");
        let line = seen.replace('\u{202e}', "");

        let input = json!({"channel": "general", "text": text});
        if seen.is_empty() {
            refused("message.send", input, "text").await;
        } else {
            let sent = olga.call("message.send", input).await;
            assert_eq!(sent["text"], seen);
            let edited = json!({"message_id": sent["id"], "text": format!("Now {text}")});
            assert_eq!(olga.call("message.edit", edited).await["text"], format!("Now {seen}"));
        }
        // A search takes it for words, or says that there are none in it. It finds itself.
        if seen.chars().any(char::is_alphanumeric) && seen.chars().count() <= 200 {
            let found = olga.call("message.search", json!({"query": text})).await;
            assert_eq!(found["items"][0]["text"], format!("Now {seen}"), "{text}");
        } else {
            refused("message.search", json!({"query": text}), "query").await;
        }
        // What another tool posts is as strange as what anybody else writes.
        match hooks::post(&s, &hook, json!({"text": text}).to_string()).await {
            Err(e) => assert_eq!((e.status, seen.as_str()), (400, "")),
            Ok(_) => {
                let page = olga.call("message.list", json!({"channel": "general", "limit": 1})).await;
                assert_eq!(page["items"][0]["text"], seen);
            }
        }

        // Neither a channel nor a handle can have such a name.
        refused("channel.create", json!({"name": text}), "name").await;
        let person = |handle: &str, name: &str, token: String| json!({"token": token, "handle": handle, "name": name});
        let token = olga.invite(json!({})).await;
        refused("invite.start", person(&text, "Ben", token.clone()), "handle").await;

        let topic = olga.call("channel.update", json!({"channel": "general", "topic": text})).await["topic"].clone();
        assert_eq!(topic, line);
        assert_eq!(olga.call("user.update", json!({"status": text})).await["user"]["status"], line);

        let input = person(&format!("ben-{}", s.ask("SELECT json_array(count(*)) FROM users").await[0]), &text, token);
        if line.is_empty() {
            refused("invite.start", input, "name").await;
            refused("workspace.update", json!({"name": text}), "name").await;
        } else {
            let (account, ben) = come_in(&s.nobody(), "invite", input).await;
            assert_eq!(account["name"], line);
            assert_eq!(ben.call("client.boot", json!({})).await["me"]["user"]["name"], line);
            assert_eq!(olga.call("workspace.update", json!({"name": text})).await["name"], line);
        }
    }
}
