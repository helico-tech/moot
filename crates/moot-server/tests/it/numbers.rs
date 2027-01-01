//! The number of a request, from the answer to the line in the log: docs/design/log.md, section 1.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::http::Method;
use futures_util::future::join_all;
use moot_api::{May, Number};
use moot_server::log::{self, Levels, Request, Settings};
use moot_server::store;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use crate::hooks::{incoming, post};
use crate::samples::sample;
use crate::server::{Client, Options, TestServer, nothing};

/// What the tests of this process wrote so far. All of them share one log, so each looks for its own numbers, or for an address that no
/// other has.
#[derive(Clone, Default)]
struct Page(Arc<Mutex<Vec<u8>>>);

impl Write for Page {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

static PAGE: OnceLock<Page> = OnceLock::new();

/// Nothing is slow in the log that the tests share. On a busy machine any request can be, and then `http.slow` takes the place of its line:
/// one for the first of its kind, and after that only a count, without a number.
pub(crate) fn listen() {
    listen_with(None);
}

fn listen_with(slow: Option<Duration>) {
    PAGE.get_or_init(|| {
        let page = Page::default();
        let levels = Levels::read("info,http=debug,hook=debug,push=debug,stream=debug").unwrap();
        log::start_in_a_test(Settings { levels, json: true, slow }, Box::new(page.clone())).unwrap();
        page
    });
}

/// The lines that are in the log by now and fit.
pub(crate) async fn lines(fits: impl Fn(&Value) -> bool) -> Vec<Value> {
    // One after the other, so with this one all before it are there. `log::flush` would also tell what is held back, as at the end.
    let last = log::whole("/healthz", "web", async {}).await.1.to_string();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        // Hundreds of tests share this page. Parse each line once, without holding up the writer.
        static READ: Mutex<Vec<Value>> = Mutex::new(Vec::new());
        {
            let mut read = READ.lock().unwrap();
            let bytes = {
                let mut page = PAGE.get().unwrap().0.lock().unwrap();
                let end = page.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                page.drain(..end).collect::<Vec<_>>()
            };
            let text = std::str::from_utf8(&bytes).unwrap();
            read.extend(text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()));
            if read.iter().rev().any(|line| line["request"] == last) {
                return read.iter().filter(|line| fits(line)).cloned().collect();
            }
        }
        assert!(Instant::now() < until, "the log writes nothing");
        sleep(Duration::from_millis(2)).await;
    }
}

pub(crate) async fn lines_of(number: &str) -> Vec<Value> {
    assert!(Number::read(number).is_some(), "{number}");
    lines(|line| line["request"] == number).await
}

pub(crate) async fn server() -> TestServer {
    listen();
    TestServer::start().await
}

/// Status, the number in the header, and what is in the answer.
async fn ask(client: &Client, method: Method, path: &str, body: Value) -> (u16, String, Value) {
    let request = client.request(method, path).header("accept", "application/json, text/event-stream").json(&body);
    let res = client.raw(request).await;
    let number = res.headers()["x-request-id"].to_str().unwrap().to_string();
    (res.status().as_u16(), number, serde_json::from_str(&res.text().await.unwrap()).unwrap_or_default())
}

fn call_of(tool: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})
}

#[tokio::test]
async fn a_failure_is_one_line_with_the_number_of_the_answer() {
    let s = server().await;
    let ada = s.admin("ada").await;
    let (hook, bot) = incoming(&ada, json!("general")).await;
    s.app.store.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE messages RENAME COLUMN text TO words")?)).await.unwrap();

    let input = json!({"channel": "general"});
    let (status, http, answer) = ask(&ada, Method::POST, "/test/api/v1/message.list", input.clone()).await;
    let says = "That didn’t work. Try again.";
    assert_eq!(
        (status, &answer["error"]["code"], &answer["error"]["message"]),
        (500, &json!("internal"), &json!(says))
    );
    assert_eq!(answer["error"]["request"], http);

    let agent = ada.with_token().await;
    let (status, mcp, answer) = ask(&agent, Method::POST, "/test/mcp", call_of("message_list", input)).await;
    let error = &answer["result"]["structuredContent"]["error"];
    assert_eq!((status, &error["code"], &error["request"]), (200, &json!("internal"), &json!(mcp)), "{answer}");

    let e = reqwest::Client::new().post(format!("http://{}{hook}", s.addr)).body(r#"{"text": "Hi"}"#);
    let res = e.send().await.unwrap();
    let hooked = res.headers()["x-request-id"].to_str().unwrap().to_string();
    let answer: Value = res.json().await.unwrap();
    assert_eq!((&answer["error"]["code"], &answer["error"]["request"]), (&json!("internal"), &json!(hooked)));

    for (number, op, via, user) in [
        (http, "message.list", "web", ada.id),
        (mcp, "message.list", "mcp", ada.id),
        (hooked, "message.send", "hook", bot),
    ] {
        let lines = lines_of(&number).await;
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line = &lines[0];
        let of = (&line["event"], &line["op"], &line["via"], &line["user"], &line["workspace"]);
        assert_eq!(of, (&json!("http.failed"), &json!(op), &json!(via), &json!(user), &json!(s.app.id)), "{line}");
        assert!(line["cause"].as_str().unwrap().contains("no such column"), "{line}");
        assert!(["ms", "db_ms", "waited_ms"].iter().all(|time| line[*time].is_number()), "{line}");
        let all = log::problems();
        let number = Number::read(&number).unwrap();
        assert!(all.iter().any(|one| one.event == "http.failed" && one.requests.contains(&number)), "{all:?}");
    }
}

/// What went well and what was refused has one line too, at `debug`, and it says of nobody that it was them.
#[tokio::test]
async fn an_answer_is_one_line_and_names_nobody() {
    let s = server().await;
    let ada = s.member("ada").await;
    let file = ada.upload("a.txt", "text/plain", b"hi").await;
    let agent = ada.with_token().await;
    let hello = json!({"channel": "general", "text": "Hello"});
    let send = "/test/api/v1/message.send";
    let (web, get, post) = ("web", Method::GET, Method::POST);
    for (client, method, path, body, (op, via, code, field)) in [
        (&ada, &post, send, hello.clone(), ("message.send", web, "ok", None)),
        (&agent, &post, send, hello.clone(), ("message.send", "api", "ok", None)),
        (&agent.clone().with("user-agent", "moot/0.8.0"), &post, send, hello, ("message.send", "cli", "ok", None)),
        (&ada, &post, send, json!({"channel": 99, "text": "Hi"}), ("message.send", web, "not_found", None)),
        (&ada, &post, send, json!({"channel": 1}), ("message.send", web, "invalid", Some("text"))),
        // What somebody typed is not the name of a field.
        (&ada, &post, send, json!({"channel": 1, "merger": "x"}), ("message.send", web, "invalid", None)),
        (&s.nobody(), &post, send, nothing(), ("message.send", web, "unauthorized", None)),
        (&agent, &post, "/test/mcp", call_of("client_boot", nothing()), ("client.boot", "mcp", "ok", None)),
        (
            &agent,
            &post,
            "/test/mcp",
            call_of("file_show", json!({"file_id": 99})),
            ("file.show", "mcp", "not_found", None),
        ),
        (&ada, &get, &format!("/test/files/{file}/a.txt"), nothing(), ("file.download", web, "ok", None)),
        (&ada, &get, "/test/files/99/merger.pdf", nothing(), ("file.download", web, "not_found", None)),
        (&ada, &get, "/healthz", nothing(), ("/healthz", web, "ok", None)),
        (&ada, &get, "/test/c/merger", nothing(), ("/{*page}", web, "not_found", None)),
        (
            &ada,
            &post,
            "/test/api/v1/message.merger",
            nothing(),
            ("/{workspace}/api/v1/{op}", web, "no_operation", None),
        ),
        (&ada, &get, send, nothing(), ("/{workspace}/api/v1/{op}", web, "no_operation", None)),
    ] {
        let (status, number, answer) = ask(client, method.clone(), path, body).await;
        let lines = lines_of(&number).await;
        assert_eq!(lines.len(), 1, "{path}, {status}: {answer}, {lines:?}");
        let line = &lines[0];
        let event = if code == "ok" { "http.request" } else { "http.refused" };
        let of = (&line["event"], &line["op"], &line["via"], &line["code"], line["field"].as_str());
        assert_eq!(
            of,
            (&json!(event), &json!(op), &json!(via), &json!(code), field),
            "{path}, {status}: {answer}, {line}"
        );
        assert!(["user", "account", "token"].iter().all(|who| line.get(who).is_none()), "{line}");
        assert_eq!(line["seq"].is_i64(), op == "message.send" && code == "ok", "{line}");
        assert!(!line.to_string().contains("merger"), "{line}");
        let error = answer.get("error").unwrap_or(&answer["result"]["structuredContent"]["error"]);
        assert!(error.is_null() || error["request"] == number, "{path}: {answer}");
        assert!(code == "ok" || !error.is_null() || op == "/{*page}", "{path}: {answer}");
    }
}

/// Also one that somebody sends does not count: it could be a text.
#[tokio::test]
async fn each_request_has_its_own_number() {
    let s = server().await;
    s.owner().call("server.set_log", sample("server.set_log")).await; // another test does it too, to the same log
    let ada = s.member("ada").await.with("x-request-id", "7k2m9xqd");
    let one = async |i: usize| {
        let input = json!({"channel": "general", "text": format!("{i}")});
        let (_, number, _) = ask(&ada, Method::POST, "/test/api/v1/message.send", input).await;
        (i, number)
    };
    // All of them wait for longer than the default of `slow`, as on a busy machine, and each has its line all the same.
    let (held, mut all) = tokio::join!(s.app.store.write(sleeps(1200)), join_all((0..10).map(one)));
    held.unwrap();
    // Each line has the event of its own message.
    let sent = s
        .ask("SELECT json_group_array(json_object('seq', seq, 'text', payload ->> '$.message.text')) FROM events")
        .await;
    for (i, number) in &all {
        let lines = lines_of(number).await;
        let event = sent.as_array().unwrap().iter().find(|one| one["text"].as_str() == Some(&i.to_string())).unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["event"], "http.request", "{lines:?}");
        assert_eq!(lines[0]["seq"], event["seq"], "{lines:?}, {event}");
    }
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all.dedup_by(|a, b| a.1 == b.1);
    assert!(all.len() == 10 && all.iter().all(|(_, number)| number != "7k2m9xqd"));
}

/// A write that does nothing for so long, and lets nobody else write.
fn sleeps(ms: u64) -> impl FnOnce(&store::Transaction, &mut store::Out) -> store::Result<()> {
    move |_, _| {
        std::thread::sleep(Duration::from_millis(ms));
        Ok(())
    }
}

/// The one that waits is not the one to blame.
#[test]
fn a_slow_answer_says_who_had_the_database() {
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "numbers::slow_answer", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && output.contains("1 passed"), "{output}{}", String::from_utf8_lossy(&run.stderr));
}

#[tokio::test]
#[ignore = "a_slow_answer_says_who_had_the_database runs this with its own log"]
async fn slow_answer() {
    listen_with(Settings::default().slow);
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let store = s.app.store.clone();
    let held = tokio::spawn(log::within(Request::new("message.search", "web", Some(1)), async move {
        store.write(sleeps(1200)).await
    }));
    sleep(Duration::from_millis(20)).await;
    let input = json!({"kind": "public", "name": "plans"});
    let (status, number, answer) = ask(&ada, Method::POST, "/test/api/v1/channel.create", input).await;
    held.await.unwrap().unwrap();
    assert_eq!(status, 200, "{answer}");
    let lines = lines_of(&number).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert_eq!(
        (&line["event"], &line["held_by"], &line["user"]),
        (&json!("http.slow"), &json!("message.search"), &json!(ada.id))
    );
    let time = |name: &str| line[name].as_f64().unwrap();
    assert!(time("waited_ms") > 1000.0 && time("db_ms") < 200.0 && time("ms") >= time("waited_ms"), "{line}");
}

/// Who sends a file slowly has a slow line, and not a slow moot. That is for the network, and not for the log.
#[tokio::test]
async fn a_slow_upload_is_not_slow() {
    let s = server().await;
    let ada = s.member("ada").await;
    let body = reqwest::Body::wrap_stream(futures_util::stream::unfold(0, async |n| {
        sleep(Duration::from_millis(if n == 0 { 0 } else { 1100 })).await;
        (n < 2).then_some((Ok::<_, io::Error>("half"), n + 1))
    }));
    let res = ada.raw(ada.request(Method::POST, "/test/api/v1/files?name=a.txt").body(body)).await;
    assert_eq!(res.status(), 200);
    let lines = lines_of(res.headers()["x-request-id"].to_str().unwrap()).await;
    assert!(lines.len() == 1 && lines[0]["event"] == "http.request", "{lines:?}");
    assert!(lines[0]["ms"].as_f64().unwrap() < 1000.0, "{lines:?}");
}

/// Nor has a download that waits for its place, also when whoever asked does not wait for it: 20 that nobody reads on hold all of them.
#[tokio::test]
async fn a_wait_that_is_given_up_is_not_slow() {
    listen();
    let s = TestServer::with(Options { limits: true, ..Default::default() }).await;
    let ada = s.member("ada").await;
    // More than what the connections hold by themselves.
    let file = ada.upload("a.bin", "application/octet-stream", &vec![0; 30_000_000]).await;
    let path = format!("/test/files/{file}/a.bin");
    let held = join_all((0..20).map(|_| ada.raw(ada.request(Method::GET, &path)))).await;
    assert!(held.iter().all(|res| res.status() == 200));
    let given_up = ada.request(Method::GET, &path).timeout(Duration::from_millis(1300));
    assert!(given_up.send().await.unwrap_err().is_timeout());
    let until = Instant::now() + Duration::from_secs(5);
    let line = loop {
        // No other test gives up a download.
        let fits = |line: &Value| line["op"] == "file.download" && line["code"] == "broke_off";
        if let Some(line) = lines(fits).await.pop() {
            break line;
        }
        assert!(Instant::now() < until, "it has no line");
        sleep(Duration::from_millis(20)).await;
    };
    assert_eq!((&line["event"], &line["code"]), (&json!("http.request"), &json!("broke_off")), "{line}");
    assert!(line["ms"].as_f64().unwrap() < 1000.0, "{line}");
    drop(held);
}

/// Who asks and goes before the answer is there: it has its line all the same.
#[tokio::test]
async fn whoever_does_not_wait_has_a_line_too() {
    let s = server().await;
    let ada = s.member("ada").await;
    let store = s.app.store.clone();
    let held = tokio::spawn(async move { store.write(sleeps(400)).await });
    sleep(Duration::from_millis(20)).await;
    let request = ada.request(Method::POST, "/test/api/v1/channel.set_notify");
    let request = request.json(&json!({"channel": "general", "notify": "all"})).timeout(Duration::from_millis(100));
    assert!(request.send().await.unwrap_err().is_timeout());
    held.await.unwrap().unwrap();
    let fits = |line: &Value| line["code"] == "broke_off" && line["op"] == "channel.set_notify";
    let until = Instant::now() + Duration::from_secs(5);
    while lines(fits).await.len() != 1 {
        assert!(Instant::now() < until, "{:?}", lines(fits).await);
        sleep(Duration::from_millis(20)).await;
    }
}

/// Wrong keys have a bucket of their own for each address: a script with an old one does not shut out who sits beside it, signed in or not.
#[tokio::test]
async fn whoever_tries_keys_is_told_to_wait_and_nobody_else() {
    listen();
    for (from, is_mcp) in [("192.0.2.77", true), ("192.0.2.78", false)] {
        let s =
            TestServer::with(Options { limits: true, from: Some(from.parse().unwrap()), ..Default::default() }).await;
        let ada = s.admin("ada").await;
        let (hook, _) = incoming(&ada, json!("general")).await;
        let agent = ada.with_token_that(May::Write).await.keeping();
        let wrong = s.nobody().with("authorization", "Bearer moot_not-a-real-token").keeping();
        let (mut refused, mut waits) = (0, 0);
        for _ in 0..400 {
            let (path, status) = if is_mcp { ("/test/mcp", 401) } else { ("/test/hooks/not-a-real-token", 404) };
            match ask(&wrong, Method::POST, path, call_of("client_boot", nothing())).await {
                (429, _, answer) => {
                    assert!(answer["error"]["retry_after"].is_u64(), "{answer}");
                    waits += 1;
                }
                (got, ..) => {
                    // The first ones, and then one now and then.
                    assert_eq!(got, status);
                    refused += 1;
                }
            }
        }
        assert!(refused >= 300 && waits > 0, "{refused}, {waits}");
        // From the same address.
        assert_eq!(ask(&agent, Method::POST, "/test/mcp", call_of("client_boot", nothing())).await.0, 200);
        assert_eq!(ask(&agent, Method::POST, "/test/api/v1/client.boot", nothing()).await.0, 200);
        ada.call("client.boot", nothing()).await;
        assert_eq!(post(&s, &hook, r#"{"text": "Hello"}"#).await.unwrap(), "ok");
        // Check the shared bucket before another hundred requests give it time to refill.
        if is_mcp {
            for (method, path) in [
                (Method::POST, "/test/api/v1/client.boot"),
                (Method::GET, "/test/files/1/a.txt"),
                (Method::POST, "/test/api/v1/files?name=a"),
            ] {
                // Meanwhile a few came back.
                let mut last = 0;
                for _ in 0..30 {
                    last = ask(&wrong, method.clone(), path, nothing()).await.0;
                    if last == 429 {
                        break;
                    }
                }
                assert_eq!(last, 429, "{path}");
            }
        }

        let visitor = s.nobody().keeping();
        for n in 0..50 {
            let (status, _, answer) = ask(&visitor, Method::POST, "/api/v1/server.info", nothing()).await;
            assert_eq!(status, 200, "somebody who wants to sign in, {n}: {answer}");
        }
        // Nor one whose session has ended: only a 401 leads the web app to the page for signing in.
        let ended = s.member("bob").await.keeping();
        ended.call("auth.logout", nothing()).await;
        for n in 0..50 {
            let (status, _, answer) = ask(&ended, Method::POST, "/test/api/v1/client.boot", nothing()).await;
            assert_eq!(status, 401, "{n}: {answer}");
        }

        let of = async |event: &str| lines(|line| line["event"] == event && line["ip"] == from).await;
        let guessing = of("auth.guessing").await;
        assert_eq!((guessing.len(), &guessing[0]["tries"]), (1, &json!(20)), "{guessing:?}");
        let limited = of("http.limited").await;
        // One at the door, and one of the workspace.
        assert!((1..=2).contains(&limited.len()) && limited[0]["limit"] == "others", "{limited:?}");
        // An address leads to nobody.
        for line in guessing.iter().chain(&limited) {
            assert!(["user", "account", "token", "request"].iter().all(|who| line.get(who).is_none()), "{line}");
        }
    }
}

/// The same for a page of another site, which has no key to guess.
#[tokio::test]
async fn another_site_is_told_to_wait_too() {
    listen();
    let from = "192.0.2.79";
    let s = TestServer::with(Options { limits: true, from: Some(from.parse().unwrap()), ..Default::default() }).await;
    let ada = s.member("ada").await;
    let theirs = ada.clone().with("origin", "https://elsewhere.example").with("sec-fetch-site", "cross-site").keeping();
    let mut refused = 0;
    while ask(&theirs, Method::POST, "/test/api/v1/client.boot", nothing()).await.0 == 403 {
        refused += 1;
        assert!(refused < 1000, "nobody told it to wait");
    }
    assert!(refused >= 300, "{refused}");
    ada.call("client.boot", nothing()).await;
    // All sites share one key, so another test may have written its example first.
    let wrong = lines(|line| line["event"] == "auth.wrong_site").await;
    assert!(!wrong.is_empty());
    for line in wrong {
        assert!(line["host"].is_string());
        assert!(["ip", "user", "account"].iter().all(|who| line.get(who).is_none()), "{line:?}");
    }
    let problem = log::problems().into_iter().find(|p| p.event == "auth.wrong_site").unwrap();
    assert!(problem.count >= refused);
    assert!(lines(|line| line["event"] == "auth.guessing" && line["ip"] == from).await.is_empty());
}

/// A new token inherits neither the id nor the calls of a revoked token.
#[tokio::test]
async fn a_new_token_was_never_used() {
    let s = server().await;
    let ada = s.member("ada").await;
    let made = async || {
        let secret = ada.call("token.create", json!({"name": "script"})).await["secret"].as_str().unwrap().to_string();
        s.nobody().with("authorization", &format!("Bearer {secret}")).keeping()
    };
    let first = made().await;
    first.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
    let list = async || ada.call("token.list", nothing()).await["items"].clone();
    let old = list().await[0].clone();
    assert_eq!(old["last_hour"], 1);
    ada.call("token.revoke", json!({"token_id": old["id"]})).await;

    let second = made().await;
    let new = list().await[0].clone();
    assert_ne!(new["id"], old["id"]);
    assert_eq!(new["last_hour"], 0);
    assert_eq!(new["last_used_at"], Value::Null);
    second.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
    assert_eq!(list().await[0]["last_hour"], 1);
}

/// Two programs that answer each other do not stop by themselves.
#[tokio::test]
async fn a_token_that_writes_very_much_is_named() {
    let s = server().await;
    let agent = s.member("ada").await.with_token().await.keeping();
    let input = |n: i32| json!({"channel": "general", "text": format!("Message {n}")});
    for n in 0..202 {
        agent.call("message.send", input(n)).await;
        if n == 199 {
            s.clock().advance(Duration::from_secs(60));
        }
    }
    let mine = lines(|line| line["event"] == "http.busy").await;
    let (messages, minutes, token) = (&mine[0]["messages"], &mine[0]["minutes"], &mine[0]["token"]);
    assert_eq!((mine.len(), messages, minutes, token), (1, &json!(201), &json!(10), &json!(1)), "{mine:?}");
    let ada = s.member("ben").await;
    assert_eq!(ada.call("token.list", nothing()).await["items"], json!([]));
    assert_eq!(agent.call("token.list", nothing()).await["items"][0]["last_hour"], 203);
    s.clock().advance(Duration::from_secs(3540));
    assert_eq!(agent.call("token.list", nothing()).await["items"][0]["last_hour"], 4);
}

#[tokio::test]
async fn an_unreadable_answer_has_its_number_beside_the_reports_own() {
    let s = server().await;
    let input = json!({"kind":"answer", "page":"/c/:channel", "version":"this", "error":"Not a name",
        "build":"/assets/index-example1.js", "location":"/assets/index-example1.js:2:75", "request":"7k2m9xqd"});
    let (status, number, _) = ask(&s.owner(), Method::POST, "/api/v1/client.report", input).await;
    assert_eq!(status, 200);
    let lines = lines_of(&number).await;
    let line = lines.iter().find(|line| line["event"] == "app.failed").unwrap();
    assert_eq!(line["answer_request"], "7k2m9xqd");
    assert_eq!(line["error"], "other");
    assert_eq!(line["at"], "/assets/index-example1.js:2:75");
}

#[tokio::test]
async fn an_old_server_page_needs_no_socket_to_report_a_failure() {
    let s = server().await;
    let input = json!({"kind":"uncaught", "page":"/server/people", "version":"this", "error":"TypeError",
        "build":"/assets/index-oldbuild.js", "location":"/assets/secret.js:secret:2"});
    let (status, number, _) = ask(&s.owner(), Method::POST, "/api/v1/client.report", input).await;
    assert_eq!(status, 200);
    let lines = lines_of(&number).await;
    let line = lines.iter().find(|line| line["event"] == "app.failed").unwrap();
    assert_eq!(line["version"], "older");
    assert_eq!(line["page"], "/server/people");
    assert!(line.get("at").is_none());
    let text = json!(lines).to_string();
    assert!(!text.contains("oldbuild") && !text.contains("secret"), "{text}");
}
