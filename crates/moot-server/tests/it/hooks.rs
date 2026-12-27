//! Webhooks at work, contract.md, section 8: what is posted to an incoming one, and what an outgoing one sends to a small
//! receiver in the test. Who may make one is in `ops/webhook.rs`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::handler::HandlerWithoutStateExt;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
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
    Err(ApiError { status, code, message, field: text("field"), retry_after: error["retry_after"].as_u64() })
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
}

impl Receiver {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/events?key=1", listener.local_addr().unwrap());
        let (tell, got) = mpsc::unbounded_channel();
        let answers = Arc::new(Mutex::new(VecDeque::new()));
        let next = answers.clone();
        let handler = async move |uri: Uri, headers: HeaderMap, body: String| {
            let _ = tell.send(Got { path: uri.to_string(), headers, body, at: Instant::now() });
            let status = next.lock().unwrap().pop_front().unwrap_or(204);
            if status == 0 {
                std::future::pending::<()>().await;
            }
            (StatusCode::from_u16(status).unwrap(), [("location", "/elsewhere")], "what nobody reads")
        };
        tokio::spawn(axum::serve(listener, handler.into_make_service()).into_future());
        Self { url, got, answers }
    }

    fn answer(&self, with: &[u16]) {
        self.answers.lock().unwrap().extend(with);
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
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
    let mut there = Receiver::start().await;
    send(&ada, json!("general"), "from before").await;
    let (_, secret) = outgoing(&ben, &there.url).await;
    let mut events = ada.events().await;
    send(&ada, json!("general"), "Hello “there” 🚲").await;
    let got = there.next().await;
    assert_eq!(got.event(), events.next("message.created").await);
    assert_eq!(got.text(), "Hello “there” 🚲");
    assert_eq!(got.path, "/events?key=1");
    let header = |name: &str| got.headers[name].to_str().unwrap();
    assert_eq!(header("content-type"), "application/json");
    assert_eq!(header("user-agent"), format!("moot/{}", moot_server::VERSION));
    assert_eq!(header("x-moot-event"), "message.created");
    let (at, signed) = header("x-moot-signature").strip_prefix("t=").unwrap().split_once(",v1=").unwrap();
    assert_eq!(at, (s.clock().now().0 / 1000).to_string());
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(format!("{at}.{}", got.body).as_bytes());
    let hex: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(signed, hex);
}

/// Only what everyone in the workspace may see: testing.md, section 9.1.
#[tokio::test]
async fn nothing_of_a_private_channel_or_a_direct_message_goes_out() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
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

#[tokio::test]
async fn it_tries_again_for_as_long_as_it_is_there() {
    let waits = [40, 80, 160, 320, 200];
    let s = trying_after(waits).await;
    let ben = s.admin("ben").await;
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

/// Nothing is lost, and what arrived does not come again.
#[tokio::test]
async fn a_restart_goes_on_where_it_was() {
    let s = trying_after([50; 5]).await;
    let ben = s.admin("ben").await;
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

/// Its place is behind every event there is, and the receiver is down until there are more than that. None is lost.
#[tokio::test]
async fn a_place_of_later_is_not_one_again() {
    let s = trying_after([50; 5]).await;
    let ben = s.admin("ben").await;
    let mut there = Receiver::start().await;
    outgoing(&ben, &there.url).await;
    let later = "DELETE FROM events; UPDATE webhooks SET cursor_seq = (SELECT ifnull(max(seq), 0) + 2 FROM events)";
    s.app.store.write(move |tx, _| Ok(tx.execute_batch(later)?)).await.unwrap();
    there.answer(&[500; 3]);
    for text in ["one", "two", "three"] {
        send(&ben, json!("general"), text).await;
    }
    for text in ["one", "one", "one", "one", "two", "three"] {
        assert_eq!(there.next().await.text(), text);
    }
}

/// Its place is of a time from which there are no events any more, or of a later copy of the database.
#[tokio::test]
async fn a_place_that_is_no_more() {
    for place in ["2", "1000000"] {
        let s = TestServer::start().await;
        let ben = s.admin("ben").await;
        let mut there = Receiver::start().await;
        outgoing(&ben, &there.url).await;
        for text in ["one", "two", "three", "four"] {
            send(&ben, json!("general"), text).await;
            assert_eq!(there.next().await.text(), text);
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
        assert_eq!(there.next().await.text(), "three", "from {place}");
        assert_eq!(there.next().await.text(), "four");
    }
}

#[tokio::test]
async fn one_that_hangs_delays_nothing_else() {
    let s = TestServer::start().await;
    let ben = s.admin("ben").await;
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
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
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
        let mut got = there.next().await;
        while got.event()["type"] == "user.updated" {
            send(&ada, json!("general"), "again").await;
            got = there.next().await;
        }
        assert_eq!(got.text(), "again");
    }
}

/// The first webhook of each workspace has the same id.
#[tokio::test]
async fn two_workspaces_do_not_mix() {
    let s = TestServer::start().await;
    let elsewhere = s.workspace("elsewhere").await;
    let (here, there) = (s.owner(), elsewhere.owner());
    let (mut got_here, mut got_there) = (Receiver::start().await, Receiver::start().await);
    assert_eq!(outgoing(&here, &got_here.url).await.0, outgoing(&there, &got_there.url).await.0);
    send(&here, json!("general"), "from here").await;
    send(&there, json!("general"), "from there").await;
    assert_eq!(
        (got_here.next().await.text(), got_there.next().await.text()),
        ("from here".into(), "from there".into())
    );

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
    let (_, _, tom) = s.nobody().sign_in("auth.demo", json!({"handle": "tom"})).await;
    let tom = tom.at("harbour-bikes");
    let mut there = Receiver::start().await;
    outgoing(&tom, &there.url).await;
    send(&tom, json!("general"), "Hello").await;
    assert!(there.is_quiet().await);
    let list = tom.call("webhook.list", nothing()).await;
    let shown: Vec<_> = list["items"].as_array().unwrap().iter().map(|w| w["kind"].as_str().unwrap()).collect();
    assert_eq!(shown, ["incoming", "outgoing", "outgoing"]);
}

/// contract.md, section 8. The other tests are quicker than that.
#[test]
fn how_long_it_waits() {
    let Times { hook, hook_tries, .. } = Times::default();
    assert_eq!((hook.as_secs(), hook_tries.map(|time| time.as_secs())), (10, [5, 30, 120, 600, 1800]));
}
