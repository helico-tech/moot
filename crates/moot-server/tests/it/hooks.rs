//! Webhooks at work, contract.md, section 8: what is posted to an incoming one, and what an outgoing one sends to a small
//! receiver in the test. Who may make one is in `ops/webhook.rs`.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::handler::HandlerWithoutStateExt;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use moot_server::events::Times;
use moot_server::store;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

use crate::ops::types;
use crate::server::{ApiError, Client, Options, TestServer, nothing};

const NOTHING: &str = "There is nothing here.";

/// Makes an incoming webhook for this channel: its path, and the id of its bot.
pub async fn incoming(client: &Client, channel: Value) -> (String, i64) {
    let input = json!({"kind": "incoming", "name": "Deploys", "channel": channel});
    let made = client.call("webhook.create", input).await;
    let path = made["post_url"].as_str().unwrap().splitn(4, '/').nth(3).unwrap();
    (format!("/{path}"), made["webhook"]["user_id"].as_i64().unwrap())
}

/// Posts as another tool does: with nothing but the address. What it answers, when that is no error.
pub async fn post(s: &TestServer, path: &str, body: impl Into<reqwest::Body>) -> Result<String, ApiError> {
    let res = reqwest::Client::new().post(format!("http://{}{path}", s.addr)).body(body).send().await.unwrap();
    let (status, headers) = (res.status().as_u16(), res.headers().clone());
    let text = res.text().await.unwrap();
    if status == 200 {
        assert_eq!(headers["content-type"], "text/plain");
        return Ok(text);
    }
    let error = serde_json::from_str::<Value>(&text).unwrap()["error"].take();
    let text = |name: &str| error[name].as_str().map(str::to_string);
    let (code, message) = (text("code").unwrap(), text("message").unwrap());
    Err(ApiError {
        status,
        code,
        message,
        field: text("field"),
        retry_after: error["retry_after"].as_u64(),
        prove: None,
    })
}

async fn says(s: &TestServer, path: &str, text: &str) -> Result<String, ApiError> {
    post(s, path, json!({"text": text}).to_string()).await
}

fn refusal(answer: Result<String, ApiError>) -> (u16, String, String) {
    let e = answer.unwrap_err();
    (e.status, e.code, e.message)
}

#[tokio::test]
async fn what_comes_in_is_a_message_of_its_bot() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
    let (path, bot) = incoming(&ben, json!("general")).await;
    let mut events = ada.events().await;
    // As Slack's senders write it, with more in it than moot knows.
    let body = json!({
        "text": "@ada <https://ci.example/212|Build 212> &lt;main&gt; passed", "username": "ci", "icon_emoji": ":tada:",
        "blocks": [{"type": "section"}], "channel": "#elsewhere",
    });
    assert_eq!(post(&s, &path, body.to_string()).await.unwrap(), "ok");
    let heard = events.up_to_now().await;
    assert_eq!(types(&heard), ["message.created"]);
    let message = &heard[0]["data"]["message"];
    assert_eq!(message["text"], "@ada [Build 212](https://ci.example/212) <main> passed");
    assert_eq!((&message["user_id"], &message["channel_id"]), (&json!(bot), &json!(s.general)));
    let me = ada.call("channel.show", json!({"channel": "general"})).await["me"].clone();
    assert_eq!((&me["unread_count"], &me["mention_count"]), (&json!(1), &json!(1)), "it is for her");

    // A cut alert is better than none.
    says(&s, &path, &"é".repeat(9000)).await.unwrap();
    let heard = events.up_to_now().await;
    assert_eq!(heard[0]["data"]["message"]["text"], "é".repeat(7999) + "…");

    // It is its own right to post, and no way in.
    let token = path.rsplit('/').next().unwrap();
    let program = s.nobody().with("authorization", &format!("Bearer {token}"));
    assert_eq!(program.fails("client.boot", nothing()).await.status, 401);
    let e = ben.fails("token.create", json!({"name": "x", "user": bot})).await;
    let why = "A webhook’s bot has no tokens.";
    assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some("user")));
}

#[tokio::test]
async fn what_comes_in_is_refused() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
    let (path, bot) = incoming(&ben, json!("general")).await;
    let none = (404, "not_found".to_string(), NOTHING.to_string());
    let elsewhere = s.workspace("elsewhere").await;
    let there = path.replacen("/test/", "/elsewhere/", 1);
    let nowhere = path.replacen("/test/", "/nowhere/", 1);
    for wrong in
        ["/test/hooks/nothing", "/test/hooks/%ff", &format!("{path}x"), &path[..path.len() - 1], &there, &nowhere]
    {
        for body in [r#"{"text": "hi"}"#, "x"] {
            assert_eq!(refusal(post(&s, wrong, body.to_string()).await), none, "{wrong}");
        }
    }
    drop(elsewhere);
    // Only a post.
    let got = s.nobody().raw(s.nobody().request(Method::GET, &path)).await;
    assert_eq!(got.status(), 404);

    let mut events = ada.events().await;
    for wrong in
        ["", "x", "null", "[]", r#"["hi"]"#, r#"{"text": null}"#, r#"{"text": 1}"#, r#"{"blocks": []}"#, "text=hi"]
    {
        let e = post(&s, &path, wrong.to_string()).await.unwrap_err();
        let why = r#"Send JSON with a text: {"text": "Hello"}."#;
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some("text")), "{wrong}");
    }
    let empty = says(&s, &path, " \n\0").await.unwrap_err();
    assert_eq!((empty.status, empty.message.as_str()), (400, "Write something first."));
    let e = says(&s, &path, &"x".repeat(300_000)).await.unwrap_err();
    assert_eq!((e.status, e.code.as_str()), (413, "too_large"));

    // Its channel is archived, and then its bot is out of it. For a private one that says nothing of its name.
    ada.call("channel.create", json!({"name": "plans"})).await;
    ben.call("channel.join", json!({"channel": "plans"})).await;
    let (plans, _) = incoming(&ben, json!("plans")).await;
    ada.call("channel.archive", json!({"channel": "plans"})).await;
    assert_eq!(refusal(says(&s, &plans, "hi").await), (409, "conflict".into(), "#plans is archived.".into()));
    let secret = s.private("secret", &[ben.id]).await;
    let (hidden, spy) = incoming(&ben, json!(secret)).await;
    says(&s, &hidden, "hi").await.unwrap();
    ben.call("channel.remove_member", json!({"channel": secret, "user": spy})).await;
    let out = "The bot of this webhook is not in its channel any more.";
    assert_eq!(refusal(says(&s, &hidden, "hi").await), (403, "forbidden".into(), out.into()));

    // Its bot was thrown out, and one that was deleted never was.
    let now = s.clock().now();
    s.app.store.write(move |tx, _| store::deactivate(tx, bot, now)).await.unwrap();
    assert_eq!(refusal(says(&s, &path, "hi").await), none);
    ben.call("webhook.delete", json!({"webhook_id": 3})).await;
    assert_eq!(refusal(says(&s, &hidden, "hi").await), none);
    let heard = events.up_to_now().await;
    assert!(!types(&heard).contains(&"message.created"), "{heard:?}");
}

/// By the rule of `message.send`: the same one again is the message that is there.
#[tokio::test]
async fn a_second_try_with_a_nonce_is_no_second_message() {
    let s = TestServer::start().await;
    let ben = s.admin("ben").await;
    let (path, _) = incoming(&ben, json!("general")).await;
    let posts = async |nonce: Value| post(&s, &path, json!({"text": "built", "nonce": nonce}).to_string()).await;
    let mut before = 0;
    let mut more = async || {
        let all = ben.call("message.list", json!({"channel": "general"})).await["count"].as_i64().unwrap();
        all - std::mem::replace(&mut before, all)
    };
    for (nonce, messages) in
        [(json!("build-212"), 1), (json!("build-213"), 1), (json!(212), 2), (json!(null), 2), (json!({"a": "b"}), 2)]
    {
        for _ in 0..2 {
            assert_eq!(posts(nonce.clone()).await.unwrap(), "ok", "{nonce}");
        }
        assert_eq!(more().await, messages, "{nonce}");
    }
    for wrong in [json!(""), json!("é"), json!("x".repeat(65))] {
        let e = posts(wrong).await.unwrap_err();
        assert_eq!((e.status, e.field.as_deref()), (400, Some("nonce")));
    }
    // Another message with it is not lost without a word.
    let e = post(&s, &path, r#"{"text": "broken", "nonce": "build-212"}"#).await.unwrap_err();
    assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (409, "conflict", Some("nonce")));
    assert_eq!(more().await, 0);
    // Another webhook has its own.
    let (other, _) = incoming(&ben, json!("general")).await;
    post(&s, &other, r#"{"text": "built", "nonce": "build-212"}"#).await.unwrap();
    assert_eq!(more().await, 1);
}

/// What the receiver got: where, with which headers, the body as it came, and when.
#[derive(Debug)]
struct Got {
    path: String,
    headers: HeaderMap,
    body: String,
    at: Instant,
}

impl Got {
    fn event(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }

    /// Whether moot says that something before it did not arrive.
    fn missed(&self) -> bool {
        self.event()["missed"].as_bool().unwrap_or_else(|| panic!("{self:?}"))
    }

    /// Of the message in it.
    fn text(&self) -> String {
        self.event()["data"]["message"]["text"].as_str().unwrap_or_else(|| panic!("{self:?}")).to_string()
    }
}

/// A small HTTP server that events are sent to.
struct Receiver {
    url: String,
    got: mpsc::UnboundedReceiver<Got>,
    /// How it answers what comes next. When there are none left: 204. 0: never.
    answers: Arc<Mutex<VecDeque<u16>>>,
    /// Whatever has this in it gets a 500. With "" it is everything.
    refused: Arc<Mutex<Option<&'static str>>>,
}

impl Receiver {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/events?key=1", listener.local_addr().unwrap());
        let (tell, got) = mpsc::unbounded_channel();
        let answers = Arc::new(Mutex::new(VecDeque::new()));
        let next = answers.clone();
        let refused = Arc::new(Mutex::new(None));
        let refuses = refused.clone();
        let handler = async move |uri: Uri, headers: HeaderMap, body: String| {
            let is_refused = refuses.lock().unwrap().is_some_and(|text: &str| body.contains(text));
            let _ = tell.send(Got { path: uri.to_string(), headers, body, at: Instant::now() });
            if is_refused {
                return (StatusCode::INTERNAL_SERVER_ERROR, [("location", "/elsewhere")], "not that one");
            }
            let status = next.lock().unwrap().pop_front().unwrap_or(204);
            if status == 0 {
                std::future::pending::<()>().await;
            }
            (StatusCode::from_u16(status).unwrap(), [("location", "/elsewhere")], "what nobody reads")
        };
        tokio::spawn(axum::serve(listener, handler.into_make_service()).into_future());
        Self { url, got, answers, refused }
    }

    fn answer(&self, with: &[u16]) {
        self.answers.lock().unwrap().extend(with);
    }

    fn refuse(&self, what: Option<&'static str>) {
        *self.refused.lock().unwrap() = what;
    }

    async fn next(&mut self) -> Got {
        timeout(Duration::from_secs(5), self.got.recv()).await.expect("nothing came for 5 s").unwrap()
    }

    /// Whether nothing comes for a moment.
    async fn is_quiet(&mut self) -> bool {
        timeout(Duration::from_millis(300), self.got.recv()).await.is_err()
    }
}

/// A server on which an outgoing webhook tries again after these milliseconds.
async fn trying_after(tries: [u64; 5]) -> TestServer {
    let times =
        Times { hook_tries: tries.map(Duration::from_millis), hook: Duration::from_millis(400), ..Default::default() };
    TestServer::with(Options { times, ..Default::default() }).await
}

/// Its id, and its signing key.
async fn outgoing(client: &Client, url: &str) -> (i64, String) {
    let made = client.call("webhook.create", json!({"kind": "outgoing", "url": url})).await;
    (made["webhook"]["id"].as_i64().unwrap(), made["secret"].as_str().unwrap().to_string())
}

async fn send(client: &Client, channel: Value, text: &str) {
    client.call("message.send", json!({"channel": channel, "text": text})).await;
}

#[tokio::test]
async fn an_event_goes_out_as_the_stream_has_it_and_signed() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.host("ben").await);
    let mut there = Receiver::start().await;
    send(&ada, json!("general"), "from before").await;
    let (id, secret) = outgoing(&ben, &there.url).await;
    let mut events = ada.events().await;
    send(&ada, json!("general"), "Hello “there” 🚲").await;
    let got = there.next().await;
    let (event, mut all) = (events.next("message.created").await, got.event());
    for field in ["seq", "type", "at", "data"] {
        assert_eq!(all[field].take(), event[field], "{field}");
        all.as_object_mut().unwrap().remove(field);
    }
    let mut channel = ada.channel(json!("general")).await;
    channel.as_object_mut().unwrap().remove("me");
    let user = ada.call("user.show", json!({"user": "ada"})).await;
    let url = format!("http://localhost:{}/test", s.addr.port());
    let workspace = json!({"id": s.app.id, "address": "test", "name": "Test", "url": url});
    let beside = json!({"workspace": workspace, "missed": false, "channel": channel, "user": user});
    assert_eq!(all, beside);
    assert_eq!(got.text(), "Hello “there” 🚲");
    assert_eq!(got.path, "/events?key=1");

    // Nothing of our own beside the three.
    let mut names: Vec<_> = got.headers.keys().map(|name| name.as_str()).collect();
    names.sort();
    let three = ["webhook-id", "webhook-signature", "webhook-timestamp"];
    assert_eq!(names, [&["accept", "content-length", "content-type", "host", "user-agent"][..], &three].concat());
    assert_eq!(got.header("content-type"), "application/json");
    assert_eq!(got.header("user-agent"), format!("moot/{}", moot_server::VERSION));
    assert_eq!(got.header("webhook-id"), format!("{id}-{}", event["seq"]));
    assert_eq!(got.header("webhook-timestamp"), (s.clock().now().0 / 1000).to_string());
    let signed = format!("{}.{}.{}", got.header("webhook-id"), got.header("webhook-timestamp"), got.body);
    let key = STANDARD.decode(secret.strip_prefix("whsec_").unwrap()).unwrap();
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).unwrap();
    mac.update(signed.as_bytes());
    assert_eq!(got.header("webhook-signature"), format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes())));
}

/// Who it was and where, for each type of event: contract.md, section 8.
#[tokio::test]
async fn it_says_who_it_was_and_where() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.host("ben").await);
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    let secret = ada.call("channel.create", json!({"name": "secret", "kind": "private"})).await["id"].clone();
    send(&ada, secret, "nobody hears this").await;
    ada.call("channel.create", json!({"name": "plans"})).await;
    ben.call("channel.join", json!({"channel": "plans"})).await;
    let said = ada.call("message.send", json!({"channel": "plans", "text": "Hello"})).await["id"].clone();
    ben.call("message.react", json!({"message_id": said, "emoji": "👍"})).await;
    ben.call("message.unreact", json!({"message_id": said, "emoji": "👍"})).await;
    ada.call("message.edit", json!({"message_id": said, "text": "Hello all"})).await;
    // An admin does it, and it is still her message.
    ben.call("message.delete", json!({"message_id": said})).await;
    ben.call("channel.update", json!({"channel": "plans", "topic": "What comes next"})).await;
    ben.call("channel.remove_member", json!({"channel": "plans", "user": "ada"})).await;
    ben.call("user.update", json!({"status": "Away"})).await;
    let (path, bot) = incoming(&ben, json!("plans")).await;
    says(&s, &path, "built").await.unwrap();
    ben.call("workspace.update", json!({"name": "Dock"})).await;
    let (ada, ben, plans, none) = (json!(ada.id), json!(ben.id), json!("plans"), json!(null));
    for (kind, channel, user) in [
        ("channel.created", &plans, &ada),
        ("member.joined", &plans, &ada),
        ("member.joined", &plans, &ben),
        ("message.created", &plans, &ada),
        ("reaction.added", &plans, &ben),
        ("reaction.removed", &plans, &ben),
        ("message.updated", &plans, &ada),
        ("message.deleted", &plans, &ada),
        ("channel.updated", &plans, &none),
        ("member.left", &plans, &ada),
        ("user.updated", &none, &none),
        ("user.created", &none, &none),
        ("member.joined", &plans, &json!(bot)),
        ("message.created", &plans, &json!(bot)),
        ("workspace.updated", &none, &none),
    ] {
        let got = there.next().await;
        let event = got.event();
        assert_eq!((&event["type"], &event["channel"]["name"], &event["user"]["id"]), (&json!(kind), channel, user));
        assert!(!got.body.contains("secret") && !got.body.contains("nobody hears"), "{}", got.body);
        if *user == json!(bot) {
            assert_eq!((&event["user"]["kind"], &event["user"]["name"]), (&json!("bot"), &json!("Deploys")));
        }
        if kind == "workspace.updated" {
            assert_eq!(event["workspace"]["name"], "Dock");
        }
    }
    assert!(there.is_quiet().await);
}

/// Only what everyone in the workspace may see: testing.md, section 9.1.
#[tokio::test]
async fn nothing_of_a_private_channel_or_a_direct_message_goes_out() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.host("ben").await);
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;

    // Its maker is in all of them.
    let secret = ben.call("channel.create", json!({"name": "secret", "kind": "private"})).await["id"].clone();
    ben.call("channel.add_member", json!({"channel": secret, "user": "ada"})).await;
    send(&ada, secret.clone(), "nobody hears this").await;
    ben.call("message.react", json!({"message_id": 1, "emoji": "👍"})).await;
    ben.call("channel.update", json!({"channel": secret, "topic": "Hidden"})).await;
    let dm = ben.call("dm.open", json!({"users": ["ada"]})).await["id"].clone();
    send(&ben, dm, "nor this").await;
    ben.call("channel.mark_read", json!({"channel": secret})).await;
    ben.call("channel.set_notify", json!({"channel": "general", "notify": "none"})).await;
    ben.call("channel.archive", json!({"channel": secret})).await;
    assert!(there.is_quiet().await);

    ada.call("channel.create", json!({"name": "plans"})).await;
    ben.call("channel.join", json!({"channel": "plans"})).await;
    send(&ada, json!("plans"), "Hello").await;
    ada.call("message.edit", json!({"message_id": 3, "text": "Hello all"})).await;
    ben.call("message.react", json!({"message_id": 3, "emoji": "👍"})).await;
    ben.call("workspace.update", json!({"name": "Dock"})).await;
    let mut all = Vec::new();
    while all.last().is_none_or(|e: &Value| e["type"] != "workspace.updated") {
        all.push(there.next().await.event());
    }
    let names = [
        "channel.created",
        "member.joined",
        "member.joined",
        "message.created",
        "message.updated",
        "reaction.added",
        "workspace.updated",
    ];
    assert_eq!(types(&all), names);
    let seqs: Vec<_> = all.iter().map(|e| e["seq"].as_i64().unwrap()).collect();
    assert!(seqs.is_sorted(), "{seqs:?}");
}

/// All tests in this process share one log. Reserve ids that only this receiver has.
async fn numbered(s: &TestServer, first: i64) {
    crate::numbers::listen();
    s.app
        .store
        .write(move |tx, _| {
            tx.execute("DELETE FROM sqlite_sequence WHERE name = 'webhooks'", [])?;
            tx.execute("INSERT INTO sqlite_sequence (name, seq) VALUES ('webhooks', ?1)", [first - 1])?;
            Ok(())
        })
        .await
        .unwrap();
}

async fn lines(id: i64, name: &str) -> Vec<Value> {
    crate::numbers::lines(|line| line["webhook"] == id && line["event"] == name).await
}

/// The receiver sees the event before the sender knows that it arrived.
async fn caught_up(client: &Client) -> Value {
    timeout(Duration::from_secs(5), async {
        loop {
            let list = client.call("webhook.list", nothing()).await;
            if list["items"].as_array().unwrap().iter().all(|hook| hook["waiting"] == 0) {
                return list["items"].clone();
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn the_last_failure_and_the_first_recovery() {
    let s = trying_after([500; 5]).await;
    numbered(&s, 801).await;
    let (ada, ben) = (s.member("ada").await, s.host("ben").await);
    let private = s.private("secret", &[ben.id]).await;
    let mut there = Receiver::start().await;
    let (id, _) = outgoing(&ben, &there.url).await;
    there.answer(&[0, 503]);
    send(&ben, json!("general"), "first").await;
    send(&ben, json!(private), "private").await;
    send(&ben, json!("general"), "second").await;
    let seq = there.next().await.event()["seq"].clone();
    assert_eq!(there.next().await.event()["seq"], seq);
    let when = s.clock().now().0;
    let failed = &ben.call("webhook.list", nothing()).await["items"][0];
    assert_eq!(failed["failed_at"], when);
    assert_eq!(failed["waiting"], 2, "private events do not count");
    assert_eq!(failed["last_hour"], 0);
    assert_eq!(failed["arrived_at"], Value::Null);
    assert_eq!(ada.fails("webhook.list", nothing()).await.status, 403);
    s.clock().advance(Duration::from_secs(1));
    let failures = lines(id, "hook.failed").await;
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0]["reason"], "timeout");
    assert_eq!(failures[0]["seq"], seq);
    assert_eq!(there.next().await.event()["seq"], seq);
    assert_eq!(there.next().await.text(), "second");
    let back = &caught_up(&ben).await[0];
    assert_eq!(back["arrived_at"], s.clock().now().0);
    assert_eq!(back["last_hour"], 2);
    assert_eq!(back["reason"], "status");
    let recoveries = lines(id, "hook.works_again").await;
    assert_eq!(recoveries.len(), 1, "{recoveries:?}");
    assert_eq!(recoveries[0]["tries"], 2);
    assert_eq!(recoveries[0]["waiting"], 1);
    let sent = lines(id, "hook.sent").await;
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["seq"], seq);
    assert!(sent[0]["ms"].is_number());
    let check = ben.call("server.check", nothing()).await;
    assert_eq!(check["webhooks"], json!([{"workspace_id": s.app.id, "id": id, "sent": 2, "failed": 2, "waiting": 0}]));
    assert!(!check["wrong"].as_array().unwrap().iter().any(|one| one["what"] == "webhook_fails"));

    let _s = s.restart().await;
    let after = &ben.call("webhook.list", nothing()).await["items"][0];
    assert_eq!(after["last_hour"], 0);
    for key in ["arrived_at", "failed_at", "reason"] {
        assert_eq!(after[key], back[key], "{key}");
    }
}

#[tokio::test]
async fn a_refusal_belongs_to_the_webhook_and_not_its_replacement() {
    let s = TestServer::start().await;
    numbered(&s, 802).await;
    let ben = s.admin("ben").await;
    let (path, _) = incoming(&ben, json!("general")).await;
    let item = async || ben.call("webhook.list", nothing()).await["items"][0].clone();
    assert_eq!(post(&s, &path, "no text").await.unwrap_err().code, "invalid");
    let failed = item().await;
    assert_eq!(failed["reason"], "invalid");
    assert_eq!(failed["failed_at"], s.clock().now().0);
    assert_eq!(lines(802, "hook.refused").await[0]["code"], "invalid");
    let failing = |check: &Value| check["wrong"].as_array().unwrap().iter().any(|one| one["what"] == "webhook_fails");
    let check = s.owner().call("server.check", nothing()).await;
    assert!(failing(&check));
    assert_eq!(check["webhooks"][0]["failed"], 1);
    s.clock().advance(Duration::from_secs(60));
    says(&s, &path, "back").await.unwrap();
    let back = item().await;
    assert_eq!(back["last_hour"], 1);
    assert_eq!(back["arrived_at"], s.clock().now().0);
    assert_eq!(back["failed_at"], failed["failed_at"]);
    assert_eq!(back["waiting"], 0);
    assert_eq!(lines(802, "hook.works_again").await[0]["tries"], 1);
    assert!(!failing(&s.owner().call("server.check", nothing()).await));
    ben.call("webhook.delete", json!({"webhook_id": 802})).await;
    incoming(&ben, json!("general")).await;
    let next = item().await;
    assert_ne!(next["id"], 802);
    assert_eq!(next["last_hour"], 0);
    assert_eq!(next["arrived_at"], Value::Null);
    let check = s.owner().call("server.check", nothing()).await;
    assert_eq!(
        check["webhooks"],
        json!([{"workspace_id": s.app.id, "id": next["id"], "sent": 0, "failed": 0, "waiting": 0}])
    );
}

/// The post has to wait for the writer. Its caller gives up before the message commits.
#[tokio::test]
async fn a_post_that_outlives_the_connection_is_counted() {
    let s = TestServer::start().await;
    let ben = s.admin("ben").await;
    let (path, _) = incoming(&ben, json!("general")).await;
    let (held, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let store = s.app.store.clone();
    let writer = tokio::spawn(async move {
        store
            .write(move |_, _| {
                held.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            })
            .await
    });
    ready.await.unwrap();
    let request = reqwest::Client::new().post(format!("http://{}{path}", s.addr)).json(&json!({"text": "still here"}));
    assert!(request.timeout(Duration::from_millis(250)).send().await.unwrap_err().is_timeout());
    release.send(()).unwrap();
    writer.await.unwrap().unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            let item = &ben.call("webhook.list", nothing()).await["items"][0];
            if item["arrived_at"] == s.clock().now().0 {
                assert_eq!(item["last_hour"], 1);
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(s.ask("SELECT json(count(*)) FROM messages WHERE text = 'still here'").await, 1);
}

#[tokio::test]
async fn a_receiver_that_posts_back_names_both_webhooks() {
    let s = TestServer::start().await;
    numbered(&s, 804).await;
    let ben = s.host("ben").await;
    let (path, _) = incoming(&ben, json!("general")).await;
    let mut there = Receiver::start().await;
    let (out, _) = outgoing(&ben, &there.url).await;
    says(&s, &path, "echo").await.unwrap();
    for _ in 0..200 {
        let event = there.next().await;
        says(&s, &path, &event.text()).await.unwrap();
    }
    assert_eq!(there.next().await.text(), "echo");
    let list = caught_up(&ben).await;
    for (n, id, way) in [(0, 804, "incoming"), (1, out, "outgoing")] {
        let busy = lines(id, "hook.busy").await;
        assert_eq!(busy.len(), 1, "{busy:?}");
        assert_eq!(busy[0]["way"], way);
        assert_eq!(busy[0]["minutes"], 10);
        assert_eq!(busy[0]["deliveries"], 201);
        assert!(busy[0].get("count").is_none());
        assert_eq!(list[n]["last_hour"], 201);
    }
    let busy = |check: &Value| check["wrong"].as_array().unwrap().iter().any(|one| one["what"] == "webhook_busy");
    let check = ben.call("server.check", nothing()).await;
    assert!(busy(&check));
    assert_eq!(check["webhooks"][0]["sent"], 201);
    assert_eq!(check["webhooks"][1]["sent"], 201);
    s.clock().advance(Duration::from_secs(600));
    assert!(!busy(&ben.call("server.check", nothing()).await));
    s.clock().advance(Duration::from_secs(3000));
    assert_eq!(caught_up(&ben).await[0]["last_hour"], 0);
}

#[tokio::test]
async fn it_tries_again() {
    let waits = [40, 80, 160, 320, 200];
    let s = trying_after(waits).await;
    let ben = s.host("ben").await;
    let mut there = Receiver::start().await;
    let (id, _) = outgoing(&ben, &there.url).await;
    // A redirect is not followed, and no answer in time is one that failed.
    there.answer(&[500, 302, 0, 404, 400, 307, 503]);
    for text in ["one", "two"] {
        send(&ben, json!("general"), text).await;
    }
    let mut last: Option<Instant> = None;
    for wait in [0, 40, 80, 160, 320, 200, 200, 200] {
        let got = there.next().await;
        assert_eq!((got.text().as_str(), got.path.as_str()), ("one", "/events?key=1"), "out of order");
        let waited = last.map_or(Duration::ZERO, |last| got.at - last);
        assert!(waited >= Duration::from_millis(wait), "{waited:?} and not {wait} ms");
        last = Some(got.at);
    }
    assert_eq!(there.next().await.text(), "two");
    // From the start again for the next one that fails. What it says by then is what goes out.
    there.answer(&[500; 20]);
    send(&ben, json!("general"), "three").await;
    let first = there.next().await;
    ben.call("message.edit", json!({"message_id": 3, "text": "3"})).await;
    let mut second = there.next().await;
    assert!(second.at - first.at < Duration::from_millis(320), "it goes on where the last one was");
    while second.text() == "three" {
        second = there.next().await; // the edit came just too late for it
    }
    assert_eq!(second.text(), "3");

    // Deleted, it stops at once, in the middle of its tries.
    ben.call("webhook.delete", json!({"webhook_id": id})).await;
    while there.got.try_recv().is_ok() {}
    assert!(there.is_quiet().await);
}

/// Nothing is left out, and what arrived does not come again.
#[tokio::test]
async fn a_restart_goes_on_where_it_was() {
    let s = trying_after([50; 5]).await;
    let ben = s.host("ben").await;
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    there.answer(&[200, 500]);
    for text in ["one", "two", "three"] {
        send(&ben, json!("general"), text).await;
    }
    assert_eq!(there.next().await.text(), "one");
    assert_eq!(there.next().await.text(), "two");
    there.answer(&[500; 10_000]); // however long the restart takes on a busy machine
    let s = s.restart().await;
    // What came before the end did not arrive either.
    there.answers.lock().unwrap().clear();
    let mut text = there.next().await.text();
    while text == "two" {
        text = there.next().await.text(); // tried again and again
    }
    assert_eq!(text, "three");
    let ben = s.app.store.read(|tx| store::user(tx, &moot_api::UserRef::Handle("ben".into()))).await.unwrap();
    send(&s.user(ben.id).await, json!("general"), "four").await;
    assert_eq!(there.next().await.text(), "four");
}

/// Its place is behind every event there is, and the receiver is down until there are more than that.
#[tokio::test]
async fn a_place_of_later_is_not_one_again() {
    let s = trying_after([50; 5]).await;
    let ben = s.host("ben").await;
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    let later = "DELETE FROM events; UPDATE webhooks SET cursor_seq = (SELECT ifnull(max(seq), 0) + 2 FROM events)";
    s.app.store.write(move |tx, _| Ok(tx.execute_batch(later)?)).await.unwrap();
    there.answer(&[500; 3]);
    for text in ["one", "two", "three"] {
        send(&ben, json!("general"), text).await;
    }
    // What the receiver has may never have happened. It is told until it hears it, and then no more.
    for text in ["one", "one", "one", "one", "two", "three"] {
        let got = there.next().await;
        assert_eq!((got.text().as_str(), got.missed()), (text, text == "one"));
    }
}

/// Its place is of a time from which there are no events any more, or of a later copy of the database.
#[tokio::test]
async fn a_place_that_is_no_more() {
    // The first two are gone: it has had both, or only the first, or the place says nothing.
    for (place, missed) in [("2", false), ("1", true), ("1000000", true)] {
        let s = TestServer::start().await;
        numbered(&s, 810).await;
        let ben = s.host("ben").await;
        let mut there = Receiver::start().await;
        outgoing(&ben, &there.url).await;
        for text in ["one", "two", "three", "four"] {
            send(&ben, json!("general"), text).await;
            let got = there.next().await;
            assert_eq!((got.text().as_str(), got.missed()), (text, false));
        }
        // The cursor moves a moment after the answer.
        let moved =
            async || s.ask("SELECT json_array(max(cursor_seq) = (SELECT max(seq) FROM events)) FROM webhooks").await;
        for _ in 0..100 {
            if moved().await == json!([1]) {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let change = format!(
            "DELETE FROM events WHERE seq <= (SELECT min(seq) FROM events WHERE type = 'message.created') + 1;
             UPDATE webhooks SET cursor_seq = {place};"
        );
        s.app.store.write(move |tx, _| Ok(tx.execute_batch(&change)?)).await.unwrap();
        let _s = s.restart().await;
        for text in ["three", "four"] {
            let got = there.next().await;
            assert_eq!((got.text().as_str(), got.missed()), (text, missed && text == "three"), "from {place}");
        }
        if place == "1" {
            let lost = lines(810, "hook.lost").await;
            assert_eq!(lost.len(), 1);
            assert!(
                lost[0].get("events").is_none(),
                "a reset can jump a million places without losing a million events"
            );
        }
    }
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// It never stops for one event: contract.md, section 8, "Delivery".
#[tokio::test]
async fn an_event_that_nobody_takes_is_left_out_after_three_days() {
    let s = trying_after([20; 5]).await;
    numbered(&s, 807).await;
    let ben = s.host("ben").await;
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    there.refuse(Some("one"));
    for text in ["one", "two", "three"] {
        send(&ben, json!("general"), text).await;
    }
    let first = there.next().await;
    s.clock().advance(3 * DAY);
    while there.got.try_recv().is_ok() {}
    for i in 0..5 {
        let got = there.next().await;
        assert_eq!((got.text().as_str(), got.missed()), ("one", false));
        // The same event, and each try has a time of its own. The first can have been on its way already.
        assert_eq!(got.header("webhook-id"), first.header("webhook-id"));
        assert!(i == 0 || got.header("webhook-timestamp") == (s.clock().now().0 / 1000).to_string());
    }
    s.clock().advance(Duration::from_millis(1));
    let mut got = there.next().await;
    while got.text() == "one" {
        got = there.next().await;
    }
    caught_up(&ben).await;
    let lost = lines(807, "hook.lost").await;
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0]["events"], 1);
    // As old as the other, and it is tried all the same.
    assert_eq!((got.text().as_str(), got.missed()), ("two", true));
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.missed()), ("three", false));
}

/// Each is tried once more, and those of the last three days all arrive, also after a restart.
#[tokio::test]
async fn a_receiver_that_was_away_for_five_days() {
    let s = trying_after([20; 5]).await;
    numbered(&s, 808).await;
    let ben = s.host("ben").await;
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    there.refuse(Some(""));
    for text in ["one", "two"] {
        send(&ben, json!("general"), text).await;
    }
    s.clock().advance(5 * DAY / 2);
    send(&ben, json!("general"), "three").await;
    send(&ben, json!("general"), "four").await;
    assert_eq!(there.next().await.text(), "one");
    s.clock().advance(5 * DAY / 2);
    let mut tried = Vec::new();
    while tried.last().is_none_or(|text| text != "three") {
        let text = there.next().await.text();
        if tried.last() != Some(&text) {
            tried.push(text);
        }
    }
    assert_eq!(tried, ["one", "two", "three"]);
    let lost = lines(808, "hook.lost").await;
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0]["events"], 2);
    let _s = s.restart().await;
    while there.got.try_recv().is_ok() {}
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.missed()), ("three", true), "the restart forgot it");
    there.refuse(None);
    let mut got = there.next().await;
    while got.text() == "three" {
        assert!(got.missed(), "nobody has heard it yet");
        got = there.next().await;
    }
    assert_eq!((got.text().as_str(), got.missed()), ("four", false));
}

/// The clean-up takes away what is behind its place. Only an event that it was to get is one that it missed.
#[tokio::test]
async fn what_the_clean_up_takes() {
    let s = trying_after([60_000; 5]).await;
    numbered(&s, 806).await;
    let (ada, ben) = (s.member("ada").await, s.host("ben").await);
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    let secret = json!(s.private("secret", &[ada.id]).await);
    let month_later = async || {
        s.clock().advance(31 * DAY);
        send(&ada, secret.clone(), "nobody hears this either").await;
        let now = s.clock().now();
        s.app.store.write(move |tx, out| store::clean_up(tx, out, now)).await.unwrap();
        s.ask("SELECT json_array(count(*)) FROM events").await
    };
    for _ in 0..5 {
        send(&ada, secret.clone(), "nobody hears this").await;
    }
    assert_eq!(month_later().await, json!([1]));
    send(&ada, json!("general"), "one").await;
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.missed()), ("one", false), "nothing happened that it was to get");

    assert!(lines(806, "hook.lost").await.is_empty());
    // These it was to get, and its next try is too late.
    there.answer(&[500]);
    send(&ada, json!("general"), "two").await;
    assert_eq!(there.next().await.text(), "two");
    send(&ada, json!("general"), "two more").await;
    send(&ada, secret.clone(), "not for the webhook").await;
    assert_eq!(month_later().await, json!([1]));
    let lost = lines(806, "hook.lost").await;
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0]["events"], 2);
    send(&ada, json!("general"), "three").await;
    let _s = s.restart().await;
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.missed()), ("three", true));
}

#[tokio::test]
async fn one_that_hangs_delays_nothing_else() {
    let s = TestServer::start().await;
    let ben = s.host("ben").await;
    let (mut stuck, mut there) = (Receiver::start().await, Receiver::start().await);
    stuck.answer(&[0; 100]);
    outgoing(&ben, &stuck.url).await;
    outgoing(&ben, &there.url).await;
    // Nobody at all is at this one.
    outgoing(&ben, "http://127.0.0.1:1/").await;
    let start = Instant::now();
    for i in 0..20 {
        send(&ben, json!("general"), &i.to_string()).await;
    }
    for i in 0..20 {
        assert_eq!(there.next().await.text(), i.to_string());
    }
    // It would wait 10 seconds for the first.
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert_eq!(stuck.next().await.text(), "0");
    assert!(stuck.is_quiet().await);
    // Nor the stop of the server.
    let start = Instant::now();
    s.stop().await;
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
}

/// Nothing goes out of a workspace that was deleted, and one that hangs does not keep it open. Restored, it goes on where it was.
#[tokio::test]
async fn it_stops_with_its_workspace() {
    let s = trying_after([50; 5]).await;
    let dock = s.workspace("dock").await;
    let ben = dock.admin("ben").await;
    s.runs_the_server(&ben, true).await;
    drop(dock);
    let (mut stuck, mut there) = (Receiver::start().await, Receiver::start().await);
    stuck.answer(&[0; 100]);
    outgoing(&ben, &stuck.url).await;
    outgoing(&ben, &there.url).await;
    send(&ben, json!("general"), "one").await;
    assert_eq!((stuck.next().await.text(), there.next().await.text()), ("one".into(), "one".into()));
    there.answer(&[500; 10_000]);
    send(&ben, json!("general"), "two").await;
    assert_eq!(there.next().await.text(), "two");
    let start = Instant::now();
    s.owner().call("workspace.delete", json!({"address": "dock"})).await;
    // What was on its way is there.
    sleep(Duration::from_millis(50)).await;
    while there.got.try_recv().is_ok() {}
    assert!(there.is_quiet().await);
    there.answers.lock().unwrap().clear();
    s.owner().call("workspace.restore", json!({"address": "dock"})).await;
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    assert_eq!(there.next().await.text(), "two");
    send(&ben, json!("general"), "three").await;
    assert_eq!(there.next().await.text(), "three");
}

/// They know the address, and need nothing else to post: contract.md, section 8.
#[tokio::test]
async fn an_incoming_one_stops_with_its_maker() {
    let s = TestServer::start().await;
    let (ben, cleo) = (s.admin("ben").await, s.admin("cleo").await);
    let ((his, _), (hers, _)) = (incoming(&ben, json!("general")).await, incoming(&cleo, json!("general")).await);
    let ben_is = |role: &str| ("user.set_role", json!({"user": "ben", "role": role}));
    let whom = json!({"user": "ben"});
    for (stop, start) in [
        (ben_is("member"), ben_is("owner")),
        (("user.deactivate", whom.clone()), ("user.reactivate", whom)),
        (ben_is("member"), ben_is("admin")),
    ] {
        // Whoever comes back is a member.
        s.owner().call("user.set_role", json!({"user": "ben", "role": "admin"})).await;
        assert_eq!(says(&s, &his, "hi").await.unwrap(), "ok", "{stop:?}");
        s.owner().call(stop.0, stop.1.clone()).await;
        let none = (404, "not_found".to_string(), NOTHING.to_string());
        assert_eq!(refusal(says(&s, &his, "still here").await), none, "{stop:?}");
        assert_eq!(says(&s, &hers, "hi").await.unwrap(), "ok");
        s.owner().call(start.0, start.1).await;
    }
    assert_eq!(says(&s, &his, "hi").await.unwrap(), "ok");
    assert_eq!(s.ask("SELECT json(count(*)) FROM messages WHERE text = 'still here'").await, 0);
}

/// Whoever made it is no admin any more, or is out: contract.md, section 8.
#[tokio::test]
async fn it_stops_with_its_maker() {
    let s = TestServer::start().await;
    numbered(&s, 811).await;
    let (ada, ben) = (s.member("ada").await, s.host("ben").await);
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    let ben_is = |role: &str| ("user.set_role", json!({"user": "ben", "role": role}));
    let whom = json!({"user": "ben"});
    for (stop, start) in [
        (ben_is("member"), ben_is("admin")),
        (("user.deactivate", whom.clone()), ("user.reactivate", whom)),
        (ben_is("member"), ben_is("owner")),
    ] {
        s.owner().call(stop.0, stop.1.clone()).await;
        send(&ada, json!("general"), "not for them").await;
        // Being an admin no more is itself something that happens, and it is not sent either.
        assert!(there.is_quiet().await, "{stop:?}");
        // What happened meanwhile is not sent later either.
        s.owner().call(start.0, start.1).await;
        // Whoever comes back is a member.
        if start.0 == "user.reactivate" {
            s.owner().call("user.set_role", json!({"user": "ben", "role": "admin"})).await;
        }
        send(&ada, json!("general"), "again").await;
        let mut got = there.next().await;
        assert!(got.missed(), "{stop:?}");
        while got.event()["type"] == "user.updated" {
            got = there.next().await;
            assert!(!got.missed(), "it was said already");
        }
        assert_eq!(got.text(), "again");
        send(&ada, json!("general"), "and again").await;
        let got = there.next().await;
        assert_eq!((got.text().as_str(), got.missed()), ("and again", false));
    }

    let stopped = lines(811, "hook.stopped").await;
    assert_eq!(stopped.len(), 3, "once per stop, not once per missed event");
    assert!(stopped.iter().all(|line| line["reason"] == "not_admin"));
    // Nothing that it was to get happened while he was a member.
    let mut role = async |role: &str| {
        let sql = format!("UPDATE users SET role = '{role}' WHERE handle = 'ben'");
        s.app.store.write(move |tx, _| Ok(tx.execute_batch(&sql)?)).await.unwrap();
        let dm = ada.call("dm.open", json!({"users": ["ben"]})).await["id"].clone();
        send(&ada, dm, "wakes it up").await;
        assert!(there.got.try_recv().is_err());
        sleep(Duration::from_millis(100)).await;
    };
    role("member").await;
    role("admin").await;
    send(&ada, json!("general"), "all is well").await;
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.missed()), ("all is well", false));
}

const INSIDE: &str =
    "Only an admin of this workspace who is a server admin too can send to an address in the server’s own network.";
const NOBODY: &str = "moot can’t send to an address that starts with 169.254 or fe80. Use another one.";

/// Not into the network of the host: contract.md, section 8, "Where it may send".
#[tokio::test]
async fn only_a_server_admin_sends_into_the_network_of_the_server() {
    let s = TestServer::start().await;
    let (cleo, ben) = (s.admin("cleo").await, s.host("ben").await);
    let outside = s.outside("root", true).await;
    for (host, for_ben) in [
        ("127.0.0.1", None),
        ("127.1", None),
        ("2130706433", None),
        ("0x7f.0.0.1", None),
        ("[::1]", None),
        ("0.0.0.0", None),
        ("[::]", None),
        ("10.0.0.1", None),
        ("100.64.0.1", None),
        ("[::ffff:127.0.0.1]", None),
        ("localhost", None),
        ("LOCALHOST", None),
        ("169.254.169.254", Some(NOBODY)),
        ("[::ffff:169.254.169.254]", Some(NOBODY)),
        ("[fe80::1]", Some(NOBODY)),
    ] {
        for url in [format!("http://{host}:1/a-key"), format!("https://user:a-key@{host}/")] {
            let input = json!({"kind": "outgoing", "url": url});
            let e = cleo.fails("webhook.create", input.clone()).await;
            let why = for_ben.unwrap_or(INSIDE);
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some("url")), "{url}");
            match for_ben {
                None => {
                    let made = ben.call("webhook.create", input).await;
                    ben.call("webhook.delete", json!({"webhook_id": made["webhook"]["id"]})).await;
                }
                Some(why) => assert_eq!(ben.fails("webhook.create", input).await.message, why, "{url}"),
            }
        }
    }
    // Whoever runs the server and is not in here has no say in it.
    let e = outside.fails("webhook.create", json!({"kind": "outgoing", "url": "http://127.0.0.1:1/"})).await;
    assert_eq!(e.status, 404);
    assert_eq!(s.ask("SELECT json(count(*)) FROM webhooks").await, 0);
}

/// A preview is not permission to keep the address if it changes before creation.
#[tokio::test]
async fn webhook_creation_checks_the_destination_again() {
    let lookups = Arc::new(AtomicUsize::new(0));
    let count = lookups.clone();
    let names = move |name: &str| {
        assert_eq!(name, "hooks.example");
        let first = count.fetch_add(1, Ordering::SeqCst) == 0;
        vec![if first { [11, 0, 7, 3].into() } else { [127, 0, 0, 1].into() }]
    };
    let options = Options { names: Some(Arc::new(names)), sends_from: Some(Arc::new(|_| None)), ..Default::default() };
    let s = TestServer::with(options).await;
    let admin = s.admin("ben").await;
    let input = json!({"kind": "outgoing", "url": " https://Hooks.Example/not-a-real-token "});
    let error = admin.fails("webhook.create", input).await;
    assert_eq!((error.status, error.field.as_deref(), error.message.as_str()), (400, Some("url"), INSIDE));
    assert_eq!(lookups.load(Ordering::SeqCst), 2);
    assert_eq!(admin.call("webhook.list", nothing()).await["count"], 0);
}

/// The machine has an address that the whole world knows, and so has the one beside it. A router keeps others away from both.
#[tokio::test]
async fn an_address_of_the_machine_itself_is_inside_too() {
    let from = |to: IpAddr| Some(if to.is_ipv4() { "11.0.7.3" } else { "2600:db7:1:2::3" }.parse().unwrap());
    let beside: Vec<IpAddr> = vec!["2600:db7:1:2::4".parse().unwrap(), "11.0.7.3".parse().unwrap()];
    let names = Some(Arc::new(move |_: &str| beside.clone()) as _);
    let s = TestServer::with(Options { names, sends_from: Some(Arc::new(from)), ..Default::default() }).await;
    let (cleo, ben) = (s.admin("cleo").await, s.host("ben").await);
    for host in ["[2600:db7:1:2::3]", "[2600:db7:1:2::4]", "11.0.7.3", "[::ffff:11.0.7.3]", "chat.example.com"] {
        let input = json!({"kind": "outgoing", "url": format!("http://{host}:1/")});
        let e = cleo.fails("webhook.create", input.clone()).await;
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, INSIDE, Some("url")), "{host}");
        // Nothing is sent there: nothing happens in a public channel.
        ben.call("webhook.create", input).await;
    }
    cleo.call("webhook.create", json!({"kind": "outgoing", "url": "http://[2600:db7:2::3]:1/"})).await;
}

/// Each name that is looked up holds a thread until the machine has an answer, and the databases work on the same threads.
#[tokio::test]
async fn names_that_nobody_answers_hold_few_threads() {
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, (done, wait)) = (asked.clone(), std::sync::mpsc::channel::<()>());
    let wait = Mutex::new(wait);
    let names = Some(Arc::new(move |_: &str| {
        count.fetch_add(1, Ordering::SeqCst);
        // Until the test is over, also when it fails.
        let _ = wait.lock().unwrap().recv();
        Vec::new()
    }) as _);
    let s = TestServer::with(Options { names, ..Default::default() }).await;
    let cleo = s.admin("cleo").await;
    // Whoever asks does not wait for it: the thread does.
    for _ in 0..2 {
        let calls = (0..20).map(|n| {
            let (cleo, url) = (cleo.clone(), format!("http://slow-{n}.example.com/"));
            tokio::spawn(async move {
                let input = json!({"kind": "outgoing", "url": url});
                let _ = timeout(Duration::from_millis(300), cleo.call("webhook.create", input)).await;
            })
        });
        for call in calls.collect::<Vec<_>>() {
            call.await.unwrap();
        }
    }
    let asked = asked.load(Ordering::SeqCst);
    drop(done);
    assert_eq!(asked, 8);
}

/// Whoever made it runs the server no more.
#[tokio::test]
async fn it_goes_by_the_rights_of_now() {
    let s = trying_after([20; 5]).await;
    let ben = s.host("ben").await;
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    send(&ben, json!("general"), "one").await;
    assert_eq!(there.next().await.text(), "one");
    s.runs_the_server(&ben, false).await;
    send(&ben, json!("general"), "two").await;
    assert!(there.is_quiet().await, "it went on into the network of the server");
    // It fails like any other: it is tried again, and nothing is missed.
    s.runs_the_server(&ben, true).await;
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.missed()), ("two", false));
}

/// A name leads to the open internet when the webhook is made, and to the machine itself when there is something to send.
#[tokio::test]
async fn a_name_that_leads_somewhere_else_later() {
    let leads: Arc<Mutex<Vec<IpAddr>>> = Arc::new(Mutex::new(vec!["1.1.1.1".parse().unwrap()]));
    let names = leads.clone();
    let times = Times { hook_tries: [Duration::from_millis(20); 5], ..Default::default() };
    let names = Some(Arc::new(move |_: &str| names.lock().unwrap().clone()) as _);
    let s = TestServer::with(Options { times, names, ..Default::default() }).await;
    let cleo = s.admin("cleo").await;
    let mut there = Receiver::start().await;
    let port = reqwest::Url::parse(&there.url).unwrap().port().unwrap();
    outgoing(&cleo, &format!("http://status.example.com:{port}")).await;
    // Before anything is sent: nothing of this test goes to that address.
    let lead = |to: &[&str]| *leads.lock().unwrap() = to.iter().map(|ip| ip.parse().unwrap()).collect();
    for to in [&["127.0.0.1"][..], &["::ffff:127.0.0.1", "169.254.169.254"], &[]] {
        lead(to);
        if to.len() == 1 {
            send(&cleo, json!("general"), "one").await;
            let e = cleo.fails("webhook.create", json!({"kind": "outgoing", "url": "http://status.example.com"})).await;
            assert_eq!(e.message, INSIDE);
        }
        assert!(there.is_quiet().await, "it went to {to:?}");
    }
    // With the rights for it, it gets there by its name.
    s.runs_the_server(&cleo, true).await;
    assert!(there.is_quiet().await, "it went somewhere by itself");
    lead(&["169.254.169.254", "127.0.0.1"]);
    let got = there.next().await;
    assert_eq!((got.text().as_str(), got.header("host")), ("one", format!("status.example.com:{port}").as_str()));
}

/// The first webhook of each workspace has the same id.
#[tokio::test]
async fn two_workspaces_do_not_mix() {
    let s = TestServer::start().await;
    let elsewhere = s.workspace("elsewhere").await;
    let (here, there) = (s.owner(), elsewhere.owner());
    s.runs_the_server(&there, true).await;
    let (mut got_here, mut got_there) = (Receiver::start().await, Receiver::start().await);
    assert_eq!(outgoing(&here, &got_here.url).await.0, outgoing(&there, &got_there.url).await.0);
    send(&here, json!("general"), "from here").await;
    send(&there, json!("general"), "from there").await;
    for (got, text, address) in
        [(got_here.next().await, "from here", "test"), (got_there.next().await, "from there", "elsewhere")]
    {
        assert_eq!((got.text().as_str(), &got.event()["workspace"]["address"]), (text, &json!(address)));
    }

    here.call("webhook.delete", json!({"webhook_id": 1})).await;
    send(&here, json!("general"), "for nobody").await;
    send(&there, json!("general"), "goes on").await;
    assert_eq!(got_there.next().await.text(), "goes on");
    assert!(got_here.is_quiet().await && got_there.is_quiet().await);
}

/// testing.md, section 4: the made-up team makes no request to anyone.
#[tokio::test]
async fn the_demo_sends_nothing() {
    let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
    let (_, _, sanne) = s.nobody().sign_in("auth.demo", json!({"handle": "sanne"})).await;
    let sanne = sanne.at("stroopwafel");
    let mut there = Receiver::start().await;
    outgoing(&sanne, &there.url).await;
    send(&sanne, json!("general"), "Hello").await;
    assert!(there.is_quiet().await);
    let list = sanne.call("webhook.list", nothing()).await;
    let shown: Vec<_> = list["items"].as_array().unwrap().iter().map(|w| w["kind"].as_str().unwrap()).collect();
    assert_eq!(shown, ["incoming", "outgoing", "outgoing"]);
}

/// contract.md, section 8. The other tests are quicker than that.
#[test]
fn how_long_it_waits() {
    let Times { hook, hook_tries, .. } = Times::default();
    assert_eq!((hook.as_secs(), hook_tries.map(|time| time.as_secs())), (10, [5, 30, 120, 600, 1800]));
}
