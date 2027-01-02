//! Web Push. What is sent goes to a push service of the test, which opens it as a browser would.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::handler::Handler;
use axum::http::{HeaderMap, StatusCode, Uri};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::May;
use moot_server::events::Times;
use moot_server::store::{self, Subscription};
use moot_server::{App, auth};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;
use web_push_native::decrypt;
use web_push_native::jwt_simple::prelude::*;

use super::refused_without_a_session;
use crate::numbers;
use crate::samples::{Browser, sample};
use crate::server::{Client, Options, TestServer, Workspace, nothing};

/// A push as it came in, opened.
#[derive(Debug)]
struct Got {
    /// Which browser it is for: the path.
    who: String,
    headers: HeaderMap,
    says: Value,
}

#[derive(Clone)]
struct Inbox {
    status: Arc<Mutex<StatusCode>>,
    got: mpsc::UnboundedSender<Got>,
}

/// A push service on this machine. `push.keep` refuses it, so its subscriptions are written into the store.
struct Service {
    url: String,
    status: Arc<Mutex<StatusCode>>,
    got: mpsc::UnboundedReceiver<Got>,
}

impl Service {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let status = Arc::new(Mutex::new(StatusCode::CREATED));
        let (tell, got) = mpsc::unbounded_channel();
        let service = take.with_state(Inbox { status: status.clone(), got: tell }).into_make_service();
        tokio::spawn(async move { axum::serve(listener, service).await });
        Self { url, status, got }
    }

    fn answers(&self, status: StatusCode) {
        *self.status.lock().unwrap() = status;
    }

    fn browser(&self, who: &str) -> Browser {
        Browser::at(&format!("{}/{who}", self.url))
    }

    /// Lets this person have their pushes here, in the session of this client.
    async fn subscribe(&self, app: &App, client: &Client, who: &str) {
        let hash = auth::hash(client.header("cookie").split_once('=').unwrap().1);
        let now = app.clock.now();
        let session =
            app.accounts.read(move |tx| store::session(tx, &hash, now)).await.unwrap().unwrap().session_id().unwrap();
        let browser = self.browser(who);
        let new = Subscription {
            user_id: client.id,
            session_id: session,
            endpoint: browser.endpoint.clone(),
            p256dh: browser.p256dh(),
            auth: URL_SAFE_NO_PAD.encode(browser.auth),
        };
        app.store.write(move |tx, _| store::add_subscription(tx, &new, now)).await.unwrap();
    }

    async fn next(&mut self) -> Got {
        timeout(Duration::from_secs(5), self.got.recv()).await.expect("no push for 5 s").unwrap()
    }

    /// For whom the next ones are, by their names.
    async fn next_for(&mut self, count: usize) -> Vec<String> {
        let mut all = Vec::new();
        for _ in 0..count {
            all.push(self.next().await.who);
        }
        all.sort();
        all
    }

    /// Nothing is on its way. What should not come would come at once.
    async fn is_quiet(&mut self) {
        if let Ok(got) = timeout(Duration::from_millis(300), self.got.recv()).await {
            panic!("a push that nobody should get: {got:?}");
        }
    }
}

async fn take(State(inbox): State<Inbox>, uri: Uri, headers: HeaderMap, body: Bytes) -> StatusCode {
    let browser = Browser::at("");
    let says = decrypt(body.to_vec(), &browser.secret, &browser.auth).unwrap();
    let says = serde_json::from_slice(&says).unwrap();
    let _ = inbox.got.send(Got { who: uri.path()[1..].into(), headers, says });
    *inbox.status.lock().unwrap()
}

async fn say(client: &Client, input: Value) -> i64 {
    client.call("message.send", input).await["id"].as_i64().unwrap()
}

async fn mention(client: &Client, who: &str) -> String {
    let input = json!({"channel": "general", "text": format!("@{who}")});
    let request = client.request(axum::http::Method::POST, &client.path("message.send")).json(&input);
    let response = client.raw(request).await.error_for_status().unwrap();
    response.headers()["x-request-id"].to_str().unwrap().to_string()
}

/// The push can be out a little later than the answer. Each line has the number and event of its message.
async fn push_lines(request: &str, event: &str, count: usize) -> Vec<Value> {
    let until = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let lines = numbers::lines_of(request).await;
        let sent = lines.iter().find(|line| line["event"] == "http.request");
        if let Some(sent) = sent
            && lines.iter().filter(|line| line["event"] == event).count() >= count
        {
            assert!(sent["seq"].is_i64());
            for line in lines.iter().filter(|line| line["event"].as_str().unwrap().starts_with("push.")) {
                assert_eq!(line["seq"], sent["seq"], "{line}");
                assert!(line.get("user").is_none() || line["event"] == "push.ended", "{line}");
            }
            return lines;
        }
        assert!(tokio::time::Instant::now() < until, "no {event}: {lines:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Whose subscriptions a workspace has, by the end of their endpoints, the oldest first.
async fn subscribed(at: &Workspace) -> Vec<String> {
    let all = at.ask("SELECT json_group_array(endpoint ORDER BY id) FROM push_subscriptions WHERE off = 0").await;
    let all = all.as_array().unwrap().iter().map(|one| one.as_str().unwrap().rsplit('/').next().unwrap().to_string());
    all.collect()
}

/// What happens after an answer is not waited for by whoever asked.
async fn soon_subscribed(at: &Workspace, who: &[&str]) {
    let wait = async {
        while subscribed(at).await != who {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    if timeout(Duration::from_secs(5), wait).await.is_err() {
        assert_eq!(subscribed(at).await, who);
    }
}

mod key {
    use super::*;

    /// It is the public half, and it stays.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let key = async |client: &Client| client.call("push.key", nothing()).await["key"].as_str().unwrap().to_string();
        let first = key(&s.owner()).await;
        let bytes = URL_SAFE_NO_PAD.decode(&first).unwrap();
        assert_eq!((bytes.len(), bytes[0]), (65, 4), "a browser wants a whole point of P-256");
        assert_eq!(key(&s.member("ada").await).await, first);
        assert_ne!(key(&other.owner()).await, first);

        let ada = s.member("ben").await;
        let s = s.restart().await;
        assert_eq!(key(&ada).await, first, "every subscription is lost with it");
        // One from before there were pushes.
        s.app.store.write(|tx, _| Ok(tx.execute_batch("UPDATE workspace SET push_key = NULL")?)).await.unwrap();
        let _s = s.restart().await;
        let second = key(&ada).await;
        assert_eq!((second.len(), second != first), (first.len(), true));
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("push.key", nothing()).await;
    }
}

mod keep {
    use super::*;

    fn google(who: &str) -> Browser {
        Browser::at(&format!("https://fcm.googleapis.com/fcm/send/{who}"))
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for _ in 0..2 {
            assert_eq!(ada.call("push.keep", google("ada").input()).await, json!({}));
        }
        let kept = "SELECT json_group_array(json_object('user', user_id, 'session', session_id, 'endpoint', endpoint,
                    'p256dh', p256dh, 'auth', auth)) FROM push_subscriptions";
        let session = s.ask_server("SELECT json(max(id)) FROM sessions").await;
        let mut one = google("ada").input();
        (one["user"], one["session"]) = (json!(ada.id), session);
        assert_eq!(s.ask(kept).await, json!([one]));
    }

    /// It asks for a browser: the token of a person gets no further than that of a bot.
    #[tokio::test]
    async fn refused() {
        refused_without_a_session("push.keep", sample("push.keep")).await;
        let s = TestServer::start().await;
        for client in [s.bot("bot").await, s.member("ada").await.with_token().await] {
            let e = client.fails("push.keep", sample("push.keep")).await;
            super::super::is(e, 403, "Only a browser can do this.");
        }
        assert_eq!(subscribed(&s).await.len(), 0);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let good = google("ada").input();
        for (field, wrong) in [
            ("endpoint", "https://example.com/fcm/send/ada"),
            ("endpoint", "http://fcm.googleapis.com/fcm/send/ada"),
            ("endpoint", "http://127.0.0.1:8484/"),
            ("endpoint", ""),
            ("p256dh", ""),
            ("p256dh", "not base64url"),
            // 65 bytes that are no point of the curve.
            ("p256dh", &URL_SAFE_NO_PAD.encode([4; 65])),
            ("auth", ""),
            ("auth", &URL_SAFE_NO_PAD.encode([1; 15])),
        ] {
            let mut input = good.clone();
            input[field] = json!(wrong);
            let e = ada.fails("push.keep", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)), "{wrong}");
        }
        for field in ["endpoint", "p256dh", "auth"] {
            let mut input = good.clone();
            input[field] = json!(null);
            assert_eq!(ada.fails("push.keep", input).await.status, 400);
        }
        assert_eq!(subscribed(&s).await.len(), 0);
    }

    /// Somebody else signed in, in the same browser.
    #[tokio::test]
    async fn a_known_browser_goes_to_whoever_has_it_now() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("push.keep", google("shared").input()).await;
        ben.call("push.keep", google("shared").input()).await;
        assert_eq!(s.ask("SELECT json_group_array(user_id) FROM push_subscriptions").await, json!([ben.id]));
    }

    #[tokio::test]
    async fn of_21_the_oldest_goes() {
        let s = numbers::server().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ben.call("push.keep", google("ben").input()).await;
        for i in 1..=20 {
            ada.call("push.keep", google(&i.to_string()).input()).await;
        }
        // It says so again: it is the newest now.
        ada.call("push.keep", google("1").input()).await;
        assert_eq!(subscribed(&s).await.len(), 21);
        let request = ada.request(axum::http::Method::POST, &ada.path("push.keep")).json(&google("21").input());
        let response = ada.raw(request).await.error_for_status().unwrap();
        let lines = numbers::lines_of(response.headers()["x-request-id"].to_str().unwrap()).await;
        for event in ["push.skipped", "push.ended"] {
            assert!(lines.iter().any(|line| line["event"] == event && line["reason"] == "too_many"), "{lines:?}");
        }
        let left: Vec<_> = ["ben".into()].into_iter().chain((3..=20).map(|i| i.to_string())).collect();
        assert_eq!(subscribed(&s).await, [left, vec!["1".into(), "21".into()]].concat());
    }
}

mod subscribe {
    use super::*;

    /// Only the browser itself can: whoever asks hears where, and nothing changes. The page itself is in `allow.rs`.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        for client in [s.owner(), s.member("ada").await, s.member("ben").await.with_token_that(May::Manage).await] {
            let asked = client.needs_a_yes("push.subscribe", nothing()).await;
            let lines = json!(["To the browser in which you say yes."]);
            assert_eq!((&asked["about"]["workspace"], &asked["about"]["lines"]), (&json!("Test"), &lines));
        }
        assert_eq!(subscribed(&s).await.len(), 0);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("push.subscribe", nothing()).await;
        let s = TestServer::start().await;
        let e = s.bot("bot").await.fails("push.subscribe", nothing()).await;
        super::super::is(e, 403, "A bot cannot do this.");
        super::super::needs_another_key(s.owner().with_token().await.fails("push.subscribe", nothing()).await);
    }

    #[tokio::test]
    async fn bad_input() {
        super::super::no_such_question("push.subscribe").await;
        let s = TestServer::start().await;
        // What the browser subscribed with goes to the step.
        assert_eq!(s.owner().fails("push.subscribe", sample("push.keep")).await.code, "invalid");
    }
}

mod unsubscribe {
    use super::*;

    /// Only one of their own.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let hers = Browser::at("https://fcm.googleapis.com/fcm/send/ada").input();
        ada.call("push.keep", hers.clone()).await;
        let input = json!({"endpoint": hers["endpoint"]});
        // Nobody learns from the answer whether there is one.
        assert_eq!(ben.call("push.unsubscribe", input.clone()).await, json!({}));
        assert_eq!(subscribed(&s).await, ["ada"]);
        for _ in 0..2 {
            assert_eq!(ada.call("push.unsubscribe", input.clone()).await, json!({}));
            assert_eq!(subscribed(&s).await.len(), 0);
        }
    }

    /// Without an endpoint all of their own, here: also with a token, that has no browser.
    #[tokio::test]
    async fn all_of_mine() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let there = s.workspace("other").await;
        let hers = there.member("ada").await;
        let google = |who: &str| Browser::at(&format!("https://fcm.googleapis.com/fcm/send/{who}")).input();
        for (client, who) in [(&ada, "one"), (&ada, "two"), (&ben, "ben"), (&hers, "elsewhere")] {
            client.call("push.keep", google(who)).await;
        }
        for _ in 0..2 {
            assert_eq!(ada.with_token().await.call("push.unsubscribe", nothing()).await, json!({}));
            assert_eq!(
                (subscribed(&s).await, subscribed(&there).await),
                (vec!["ben".into()], vec!["elsewhere".into()])
            );
        }
    }

    /// A page says at each load what its browser has. That undoes nothing; who turns them on there gets them.
    #[tokio::test]
    async fn all_of_mine_until_i_turn_them_on() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let phone = Browser::at("https://fcm.googleapis.com/fcm/send/phone").input();
        ada.call("push.keep", phone.clone()).await;
        ada.call("push.unsubscribe", nothing()).await;
        for _ in 0..2 {
            let e = ada.fails("push.keep", phone.clone()).await;
            super::super::is(e, 410, "Notifications were turned off on all your devices.");
            assert_eq!(subscribed(&s).await.len(), 0);
        }
        // A browser that subscribes anew has another key, and maybe the same address.
        let mut anew = phone.clone();
        anew["auth"] = json!(URL_SAFE_NO_PAD.encode([8; 16]));
        ada.call("push.keep", anew).await;
        assert_eq!(subscribed(&s).await, ["phone"]);
        // And whoever signs in there next is somebody else.
        ada.call("push.unsubscribe", nothing()).await;
        ben.call("push.keep", phone).await;
        assert_eq!(subscribed(&s).await, ["phone"]);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("push.unsubscribe", sample("push.unsubscribe")).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for input in [json!({"endpoint": 1}), json!({"endpoint": "x", "p256dh": "y"})] {
            assert_eq!(s.owner().fails("push.unsubscribe", input).await.status, 400);
        }
    }
}

mod sending {
    use super::*;

    /// All that contract.md, section 6, says of one.
    #[tokio::test]
    async fn a_push_is_what_the_contract_says() {
        let url = Some("https://chat.example.com".to_string());
        for (url, contact) in [(None, "https://moot.helico.app"), (url, "https://chat.example.com")] {
            let s = TestServer::with(Options { url, ..Default::default() }).await;
            let mut service = Service::start().await;
            let (ada, ben) = (s.member("ada").await, s.member("ben").await);
            service.subscribe(&s.app, &ada, "ada").await;
            let text = "## **Hello** @ada,\nsee [the plan](https://x.nl)";
            let id = say(&ben, json!({"channel": "general", "text": text})).await;
            let got = service.next().await;
            let tag = |id: i64| format!("{}-message-{id}", s.app.id);
            let (general, title) = (s.general, "ben in #general");
            let link = format!("/test/c/{general}?m={id}");
            let says = json!({"title": title, "body": "Hello @ada, see the plan", "tag": tag(id), "url": link});
            assert_eq!((got.who.as_str(), got.says), ("ada", says));

            let header = |name: &str| got.headers[name].to_str().unwrap();
            assert_eq!((header("ttl"), header("urgency")), ("43200", "high"));
            assert_eq!(header("content-encoding"), "aes128gcm");
            let (token, key) = header("authorization").strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
            assert_eq!(ada.call("push.key", nothing()).await["key"], key);
            let key = ES256PublicKey::from_bytes(&URL_SAFE_NO_PAD.decode(key).unwrap()).unwrap();
            let options = VerificationOptions {
                allowed_audiences: Some(["http://127.0.0.1".to_string()].into()),
                required_subject: Some(contact.into()),
                ..Default::default()
            };
            key.verify_token::<NoCustomClaims>(token, Some(options)).unwrap();

            // A reply, and a direct message.
            let reply = say(&ben, json!({"channel": "general", "thread_id": id, "text": "@ada again"})).await;
            let link = format!("/test/c/{general}/t/{id}?m={reply}");
            let says = json!({"title": title, "body": "@ada again", "tag": tag(reply), "url": link});
            assert_eq!(service.next().await.says, says);
            let dm = ben.call("dm.open", json!({"users": ["ada"]})).await["id"].as_i64().unwrap();
            let direct = say(&ben, json!({"channel": dm, "text": "Psst"})).await;
            let link = format!("/test/c/{dm}?m={direct}");
            let says = json!({"title": "ben", "body": "Psst", "tag": tag(direct), "url": link});
            assert_eq!(service.next().await.says, says);
            let file = ben.upload("plan.pdf", "application/pdf", b"%PDF-1.7 the plan").await;
            say(&ben, json!({"channel": dm, "file_ids": [file]})).await;
            assert_eq!(service.next().await.says["body"], "Sent plan.pdf");
        }
    }

    /// Whoever looks at moot needs no push: until two minutes after the last word of a client of theirs, or until `away`.
    #[tokio::test]
    async fn who_is_looking_gets_none() {
        let s = TestServer::start().await;
        let mut service = Service::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        service.subscribe(&s.app, &ada, "ada").await;
        service.subscribe(&s.app, &cara, "cara").await;
        let all = json!({"channel": "general", "text": "@channel"});
        let presence = async |state: &str| drop(ada.call("presence.set", json!({"state": state})).await);

        presence("active").await;
        s.clock().advance(Duration::from_millis(119_999));
        say(&ben, all.clone()).await;
        assert_eq!(service.next_for(1).await, ["cara"]);
        service.is_quiet().await;
        s.clock().advance(Duration::from_millis(1));
        say(&ben, all.clone()).await;
        assert_eq!(service.next_for(2).await, ["ada", "cara"]);

        presence("active").await;
        presence("away").await;
        say(&ben, all).await;
        assert_eq!(service.next_for(2).await, ["ada", "cara"]);
    }

    /// Who signs out at the desk and walks off gets the next one on the phone, however the session has ended.
    #[tokio::test]
    async fn who_signs_out_is_not_looking_any_more() {
        let s = TestServer::start().await;
        let mut service = Service::start().await;
        let (phone, ben) = (s.member("ada").await, s.member("ben").await);
        service.subscribe(&s.app, &phone, "phone").await;
        // The phone has a page open too, that nobody looks at.
        let (_page, mut his) = (phone.events().await, ben.events().await);
        let hers = json!({"channel": "general", "text": "@ada"});
        // `slept`: the connection of the desk had broken off by then, as that of a laptop that sleeps.
        let ways = ["auth.logout", "auth.revoke_session"].into_iter().flat_map(|how| [(how, false), (how, true)]);
        for (how, slept) in ways {
            let desk = phone.with_session().await;
            let mut stream = desk.events().await;
            desk.call("presence.set", json!({"state": "active"})).await;
            assert_eq!(his.next("presence").await["data"]["active_user_ids"], json!([phone.id]));
            if slept {
                stream.leave().await;
                assert!(!stream.broke().await);
            }
            say(&ben, hers.clone()).await;
            service.is_quiet().await;
            if how == "auth.logout" {
                desk.call(how, nothing()).await;
            } else {
                let all = desk.call("auth.list_sessions", nothing()).await;
                let one = all["items"].as_array().unwrap().iter().find(|one| one["current"] == true).unwrap();
                phone.call(how, json!({"session_id": one["id"]})).await;
            }
            if !slept {
                assert_eq!(stream.closed().await, (4401, "signed out".into()));
            }
            assert_eq!(his.next("presence").await["data"]["active_user_ids"], json!([]), "{how}, slept: {slept}");
            say(&ben, hers.clone()).await;
            assert_eq!(service.next_for(1).await, ["phone"], "{how}, slept: {slept}");
        }

        // The end of another session changes nothing for who is looking at this one.
        let desk = phone.with_session().await;
        let mut stream = desk.events().await;
        desk.call("presence.set", json!({"state": "active"})).await;
        phone.call("presence.set", json!({"state": "active"})).await;
        desk.call("auth.logout", nothing()).await;
        assert_eq!(stream.closed().await, (4401, "signed out".into()));
        say(&ben, hers).await;
        service.is_quiet().await;
    }

    /// The table of "Who is notified" is tested in `ops/message.rs`; this is that the pushes follow it.
    #[tokio::test]
    async fn only_who_is_notified_gets_one_on_every_device() {
        let s = TestServer::start().await;
        let mut service = Service::start().await;
        let (ada, ben, cara, dan) =
            (s.member("ada").await, s.member("ben").await, s.member("cara").await, s.member("dan").await);
        for (client, who) in [(&ada, "ada"), (&ben, "ben"), (&cara, "cara"), (&dan, "dan")] {
            service.subscribe(&s.app, client, who).await;
        }
        service.subscribe(&s.app, &ada.with_session().await, "ada-phone").await;
        cara.call("channel.set_notify", json!({"channel": "general", "notify": "all"})).await;
        dan.call("channel.set_notify", json!({"channel": "general", "notify": "none"})).await;

        say(&ben, json!({"channel": "general", "text": "For @ada and @dan"})).await;
        assert_eq!(service.next_for(3).await, ["ada", "ada-phone", "cara"]);
        let first = say(&ben, json!({"channel": "general", "text": "For nobody"})).await;
        assert_eq!(service.next_for(1).await, ["cara"]);
        // A change of it is no news, and neither is a reaction.
        ben.call("message.edit", json!({"message_id": first, "text": "For @ada"})).await;
        cara.call("message.react", json!({"message_id": first, "emoji": "🎉"})).await;
        // They cannot read it.
        let secret = s.private("secret", &[ben.id, dan.id]).await;
        say(&ben, json!({"channel": secret, "text": "Not for @ada"})).await;
        service.is_quiet().await;
    }

    #[tokio::test]
    async fn a_second_try_with_the_same_nonce_is_no_news() {
        let s = TestServer::start().await;
        let mut service = Service::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        service.subscribe(&s.app, &ada, "ada").await;
        let input = json!({"channel": "general", "text": "@ada", "nonce": "one"});
        say(&ben, input.clone()).await;
        service.next().await;
        say(&ben, input).await;
        service.is_quiet().await;
    }

    #[tokio::test]
    async fn who_is_in_two_workspaces_sees_which_one_it_is() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let mut service = Service::start().await;
        let (ada, there) = (s.member("ada").await, other.member("ada").await);
        let (ben, bens) = (s.member("ben").await, s.owner());
        service.subscribe(&s.app, &ada, "ada-here").await;
        service.subscribe(&other.app, &there, "ada-there").await;
        service.subscribe(&s.app, &ben, "ben").await;
        say(&bens, json!({"channel": "general", "text": "@channel"})).await;
        let mut titles = Vec::new();
        for _ in 0..2 {
            let got = service.next().await;
            titles.push((got.who, got.says["title"].as_str().unwrap().to_string()));
        }
        titles.sort();
        let title = |who: &str, title: &str| (who.to_string(), title.to_string());
        assert_eq!(titles, [title("ada-here", "olga in #general · Test"), title("ben", "olga in #general")]);
        say(&other.owner(), json!({"channel": "general", "text": "@ada"})).await;
        let got = service.next().await;
        assert_eq!((got.who.as_str(), &got.says["title"]), ("ada-there", &json!("olga-other in #general · other")));
        assert!(got.says["url"].as_str().unwrap().starts_with("/other/c/"));
    }

    #[tokio::test]
    async fn a_browser_that_took_it_back_is_forgotten_and_any_other_failure_is_not() {
        let s = numbers::server().await;
        let mut service = Service::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        for status in [StatusCode::NOT_FOUND, StatusCode::GONE] {
            service.subscribe(&s.app, &ada, "ada").await;
            for other in [StatusCode::TOO_MANY_REQUESTS, StatusCode::INTERNAL_SERVER_ERROR, StatusCode::FORBIDDEN] {
                service.answers(other);
                say(&ben, json!({"channel": "general", "text": "@ada"})).await;
                service.next().await;
            }
            service.is_quiet().await;
            assert_eq!(subscribed(&s).await, ["ada"]);
            service.answers(status);
            let lines = push_lines(&mention(&ben, "ada").await, "push.skipped", 1).await;
            for event in ["push.skipped", "push.ended"] {
                assert!(lines.iter().any(|line| line["event"] == event && line["reason"] == "gone"), "{lines:?}");
            }
            service.next().await;
            soon_subscribed(&s, &[]).await;
        }
    }

    /// Neither those under way nor those that wait for a place keep it open, and none of them goes out.
    #[tokio::test]
    async fn they_end_with_their_workspace() {
        let s = TestServer::start().await;
        let dock = s.workspace("dock").await;
        let (ada, ben) = (dock.member("ada").await, dock.member("ben").await);
        let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let service = Service { url, ..Service::start().await };
        for i in 0..12 {
            service.subscribe(&dock.app, &ada, &i.to_string()).await;
        }
        say(&ben, json!({"channel": "general", "text": "@ada"})).await;
        // Four are under way, and the others wait.
        let (mut first, _) = timeout(Duration::from_secs(5), silent.accept()).await.unwrap().unwrap();
        first.read_u8().await.unwrap();
        drop(dock);
        s.owner().call("workspace.delete", json!({"address": "dock"})).await;
        s.owner().call("workspace.restore", json!({"address": "dock"})).await;
        assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada");
    }

    /// A push service that takes the connection and says nothing.
    #[tokio::test]
    async fn nobody_waits_for_a_push_service() {
        let s = TestServer::start().await;
        let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let service = Service { url, ..Service::start().await };
        service.subscribe(&s.app, &ada, "ada").await;
        let sent = say(&ben, json!({"channel": "general", "text": "@ada"}));
        timeout(Duration::from_secs(5), sent).await.expect("the message waited for the push");
        timeout(Duration::from_secs(5), silent.accept()).await.expect("nothing was sent").unwrap();
    }

    /// A push service that takes the connection and says nothing, for as many as it likes.
    struct Silent(TcpListener);

    impl Silent {
        async fn start() -> Self {
            Self(TcpListener::bind("127.0.0.1:0").await.unwrap())
        }

        async fn next(&self) -> TcpStream {
            timeout(Duration::from_secs(5), self.0.accept()).await.expect("nothing was sent").unwrap().0
        }

        /// Somebody with this many browsers there.
        async fn has(&self, app: &App, client: &Client, count: usize) {
            let service = Service { url: format!("http://{}", self.0.local_addr().unwrap()), ..Service::start().await };
            for i in 0..count {
                service.subscribe(app, client, &format!("{}-{i}", client.id)).await;
            }
        }
    }

    #[tokio::test]
    async fn who_never_answers_holds_up_nobody_else() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let (mut service, silent) = (Service::start().await, Silent::start().await);
        let (ada, ben, eve, zed) =
            (s.member("ada").await, s.member("ben").await, s.member("eve").await, other.member("zed").await);
        silent.has(&s.app, &eve, 20).await;
        service.subscribe(&s.app, &ada, "ada").await;
        service.subscribe(&other.app, &zed, "zed").await;
        // As many as there are places, and more.
        for _ in 0..3 {
            say(&ben, json!({"channel": "general", "text": "@eve"})).await;
        }
        say(&ben, json!({"channel": "general", "text": "@ada"})).await;
        assert_eq!(service.next_for(1).await, ["ada"]);
        // The whole workspace is full.
        let fay = s.member("fay").await;
        silent.has(&s.app, &fay, 20).await;
        say(&ben, json!({"channel": "general", "text": "@fay"})).await;
        say(&other.owner(), json!({"channel": "general", "text": "@zed"})).await;
        assert_eq!(service.next_for(1).await, ["zed"]);
    }

    #[tokio::test]
    async fn a_broken_tls_connection_says_so() {
        let s = numbers::server().await;
        let silent = Silent::start().await;
        let url = format!("https://{}", silent.0.local_addr().unwrap());
        let service = Service { url, ..Service::start().await };
        service.subscribe(&s.app, &s.member("ada").await, "private-address").await;
        let request = mention(&s.owner(), "ada").await;
        let mut tried = silent.next().await;
        // It speaks plain HTTP, not TLS.
        tried.read_u8().await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut tried, b"HTTP/1.1 400 Bad Request\r\n\r\n").await.unwrap();
        let lines = push_lines(&request, "push.failed", 1).await;
        let failure = lines.iter().find(|line| line["event"] == "push.failed").unwrap();
        assert_eq!(failure["reason"], "tls", "{failure}");
        assert!(!failure.to_string().contains("private-address"));
    }

    #[tokio::test]
    async fn one_bad_browser_among_nine_good_ones_is_not_a_failed_service() {
        let s = numbers::server().await;
        let other = s.workspace("other").await;
        let mut service = Service::start().await;
        let (ada, ben) = (s.member("ada").await, other.member("ben").await);
        for i in 0..9 {
            service.subscribe(&s.app, &ada, &i.to_string()).await;
        }
        service.subscribe(&other.app, &ben, "private-address").await;
        service.answers(StatusCode::FORBIDDEN);
        let first = mention(&other.owner(), "ben").await;
        let lines = push_lines(&first, "push.failed", 1).await;
        let failure = lines.iter().find(|line| line["event"] == "push.failed").unwrap();
        assert_eq!((&failure["reason"], &failure["status"]), (&json!("status"), &json!(403)));
        assert!(!failure.to_string().contains("private-address"));
        // Even when the nine in the other workspace have not been tried in the last ten minutes.
        s.clock().advance(Duration::from_secs(600));
        let second = mention(&other.owner(), "ben").await;
        assert_eq!(service.next_for(2).await, ["private-address"; 2]);
        service.is_quiet().await;
        assert!(!numbers::lines_of(&second).await.iter().any(|line| line["event"] == "push.service_down"));
        let check = s.owner().call("server.check", nothing()).await;
        assert!(!check["wrong"].as_array().unwrap().iter().any(|one| one["what"] == "push_fails"));
        service.answers(StatusCode::CREATED);
        let lines = push_lines(&mention(&s.owner(), "ada").await, "push.sent", 9).await;
        assert!(!lines.iter().any(|line| line["event"] == "push.works_again"));
        let check = s.owner().call("server.check", nothing()).await;
        assert_eq!(
            check["pushes"],
            json!([{
                "service": "test", "browsers": 10, "sent": 9, "failed": 2, "skipped": [], "last_sent_at": s.clock().now().0
            }])
        );
        assert!(!check.to_string().contains("private-address"));
    }

    #[tokio::test]
    async fn an_address_that_never_answers_rests() {
        numbers::listen();
        // The recovering service has this same real-time deadline, even when the test clock moves.
        let times = Times { push: Duration::from_secs(1), ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let (silent, eve, ben) = (Silent::start().await, s.member("eve").await, s.member("ben").await);
        let skipped = async |reason: &str| {
            let lines = push_lines(&mention(&ben, "eve").await, "push.skipped", 1).await;
            assert!(lines.iter().any(|line| line["reason"] == reason), "{lines:?}");
            assert!(!lines.iter().any(|line| line["event"] == "push.sent"));
        };
        skipped("no_subscription").await;
        silent.has(&s.app, &eve, 1).await;
        eve.call("presence.set", json!({"state": "active"})).await;
        skipped("looking").await;
        eve.call("presence.set", json!({"state": "away"})).await;
        for i in 0..3 {
            if i == 2 {
                s.clock().advance(Duration::from_secs(600));
            }
            let number = mention(&ben, "eve").await;
            let mut tried = silent.next().await;
            // It ends when the server gives up.
            tried.read_to_end(&mut Vec::new()).await.unwrap();
            if i == 2 {
                let lines = push_lines(&number, "push.service_down", 1).await;
                let down = lines.iter().find(|line| line["event"] == "push.service_down").unwrap();
                assert_eq!((&down["reason"], &down["browsers"]), (&json!("silent"), &json!(1)));
            }
        }
        skipped("resting").await;
        let check = s.owner().call("server.check", nothing()).await;
        let down = |check: &Value| check["wrong"].as_array().unwrap().iter().any(|one| one["what"] == "push_fails");
        assert!(down(&check));
        assert_eq!(check["pushes"][0]["service"], "none");
        assert_eq!(check["pushes"][0]["skipped"], json!([{"reason": "no_subscription", "count": 1}]));
        assert_eq!(
            check["pushes"][1],
            json!({
                "service": "test", "browsers": 1, "sent": 0, "failed": 3, "last_sent_at": null,
                "skipped": [{"reason": "looking", "count": 1}, {"reason": "resting", "count": 1}]
            })
        );
        assert!(timeout(Duration::from_millis(300), silent.0.accept()).await.is_err(), "it was tried again");
        assert_eq!(subscribed(&s).await.len(), 1, "it is only for a while");
        let mut service = Service::start().await;
        for i in 1..=2 {
            service.subscribe(&s.app, &eve, &i.to_string()).await;
            let number = mention(&ben, "eve").await;
            // Let the local service answer before scanning the shared log on the same runtime.
            assert_eq!(service.next_for(i).await, (1..=i).map(|id| id.to_string()).collect::<Vec<_>>());
            let wait_for = if i == 1 { "push.works_again" } else { "push.sent" };
            let lines = push_lines(&number, wait_for, i).await;
            let works: Vec<_> = lines.iter().filter(|line| line["event"] == "push.works_again").collect();
            if i == 1 {
                assert_eq!(works.len(), 1);
                assert_eq!(works[0]["failed"], 3, "skips do not count");
                let check = s.owner().call("server.check", nothing()).await;
                assert!(!down(&check));
                assert_eq!(check["pushes"][1]["sent"], 1);
            } else {
                assert!(works.is_empty());
            }
        }
    }

    /// It waits behind others, and meanwhile the message is not for them any more.
    #[tokio::test]
    async fn what_waits_goes_only_to_who_may_still_read_it() {
        let s = TestServer::start().await;
        let (mut service, silent) = (Service::start().await, Silent::start().await);
        let ben = s.member("ben").await;
        let mut people = Vec::new();
        for who in ["ada", "cara", "dan", "finn", "gus", "hal"] {
            people.push(s.member(who).await);
            service.subscribe(&s.app, people.last().unwrap(), who).await;
        }
        let [ada, cara, dan, finn, _gus, hal] = &people[..] else { unreachable!() };
        // She hears of every message there: nothing but the end of one can take her out.
        let every = s.private("every", &[ben.id, ada.id]).await;
        ada.call("channel.set_notify", json!({"channel": every, "notify": "all"})).await;
        let secret = s.private("secret", &[ben.id, cara.id, dan.id, finn.id, hal.id]).await;
        for who in ["eve", "fay"] {
            silent.has(&s.app, &s.member(who).await, 4).await;
        }
        say(&ben, json!({"channel": "general", "text": "@eve @fay"})).await;
        // All eight places are taken, until these are dropped.
        let mut held = Vec::new();
        for _ in 0..8 {
            held.push(silent.next().await);
        }

        let deleted = say(&ben, json!({"channel": every, "text": "The salary list"})).await;
        for who in ["cara", "dan", "finn", "hal"] {
            say(&ben, json!({"channel": secret, "text": format!("@{who} the salary list")})).await;
        }
        let kept = say(&ben, json!({"channel": "general", "text": "@gus the van"})).await;
        ben.call("message.delete", json!({"message_id": deleted})).await;
        ben.call("channel.remove_member", json!({"channel": secret, "user": "cara"})).await;
        let (id, now) = (dan.id, s.clock().now());
        s.app.store.write(move |tx, _| store::deactivate(tx, id, now)).await.unwrap();
        finn.call("push.unsubscribe", json!({"endpoint": service.browser("finn").endpoint})).await;
        hal.call("channel.set_notify", json!({"channel": secret, "notify": "none"})).await;
        ben.call("message.edit", json!({"message_id": kept, "text": "@gus the bus"})).await;
        service.is_quiet().await;

        drop(held);
        let got = service.next().await;
        assert_eq!((got.who.as_str(), &got.says["body"]), ("gus", &json!("@gus the bus")));
        service.is_quiet().await;
    }

    /// What `push.keep` would refuse can still be in the database: the data folder can be somebody else's.
    #[tokio::test]
    async fn a_hostile_row_is_never_called() {
        let s = TestServer::with(Options { real_pushes: true, ..Default::default() }).await;
        let mut service = Service::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        service.subscribe(&s.app, &ada, "ada").await;
        say(&ben, json!({"channel": "general", "text": "@ada"})).await;
        soon_subscribed(&s, &[]).await;
        service.is_quiet().await;
    }

    /// Who presses Send and puts the phone away.
    #[tokio::test]
    async fn it_goes_out_when_whoever_wrote_it_is_gone() {
        let s = TestServer::start().await;
        let mut service = Service::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        service.subscribe(&s.app, &ada, "ada").await;
        // The database is busy, so that the message waits.
        let (held, holds) = tokio::sync::oneshot::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let store = s.app.store.clone();
        let busy = tokio::spawn(async move {
            let hold = store.write(move |_, _| {
                let _ = held.send(());
                let _ = wait.recv();
                Ok(())
            });
            hold.await.unwrap();
        });
        holds.await.unwrap();
        let request = ben.request(axum::http::Method::POST, &ben.path("message.send"));
        let request = request.json(&json!({"channel": "general", "text": "@ada"})).timeout(Duration::from_millis(300));
        assert!(request.send().await.is_err_and(|e| e.is_timeout()));
        // Until the server has seen that the connection is closed.
        tokio::time::sleep(Duration::from_millis(100)).await;
        go.send(()).unwrap();
        busy.await.unwrap();
        assert_eq!(service.next_for(1).await, ["ada"]);
    }

    #[tokio::test]
    async fn nothing_of_the_demo_leaves_the_server() {
        let s = TestServer::with(Options { demo: true, empty: true, ..Default::default() }).await;
        let mut service = Service::start().await;
        let (_, _, sanne) = s.nobody().at("stroopwafel").sign_in("auth.demo", json!({"handle": "sanne"})).await;
        let (_, _, daan) = s.nobody().at("stroopwafel").sign_in("auth.demo", json!({"handle": "daan"})).await;
        service.subscribe(&s.server.at("stroopwafel"), &sanne, "sanne").await;
        // It is stored, as anywhere else.
        sanne.call("push.key", nothing()).await;
        sanne.call("push.keep", Browser::at("https://fcm.googleapis.com/fcm/send/sanne").input()).await;
        say(&daan, json!({"channel": "general", "text": "@sanne"})).await;
        service.is_quiet().await;
    }
}

mod signing_out {
    use super::*;

    /// Ada has two browsers and is in two workspaces, Ben has one browser.
    async fn everyone(s: &TestServer, other: &Workspace, service: &Service) -> (Client, Client) {
        let (ada, there) = (s.member("ada").await, other.member("ada").await);
        // The same browser, so the same session.
        let there = ada.at(&there.address).with_id(there.id);
        let phone = ada.with_session().await;
        service.subscribe(&s.app, &ada, "ada").await;
        service.subscribe(&other.app, &there, "ada-there").await;
        service.subscribe(&s.app, &phone, "ada-phone").await;
        service.subscribe(&s.app, &s.member("ben").await, "ben").await;
        (ada, phone)
    }

    #[tokio::test]
    async fn a_session_takes_its_pushes_with_it_in_every_workspace() {
        for how in ["here", "from another device", "with its passkey"] {
            let s = TestServer::start().await;
            let other = s.workspace("other").await;
            let mut service = Service::start().await;
            let (ada, phone) = everyone(&s, &other, &service).await;
            let left: &[&str] = &["ada-phone", "ben"];
            match how {
                "here" => drop(ada.call("auth.logout", nothing()).await),
                "from another device" => {
                    let list = ada.call("auth.list_sessions", nothing()).await;
                    let hers = list["items"].as_array().unwrap().iter().find(|one| one["current"] == true);
                    let session = &hers.unwrap()["id"];
                    phone.call("auth.revoke_session", json!({"session_id": session})).await;
                }
                _ => {
                    let add =
                        "INSERT INTO passkeys (account_id, credential_id, data, host, name, created_at, last_used_at)
                               SELECT id, ?1, '{}', 'localhost', 'x', 0, 0 FROM accounts WHERE handle = 'ada'";
                    let add = s.server.accounts.write(move |tx, _| {
                        tx.execute(add, [b"1".as_slice()])?;
                        Ok(tx.execute(add, [b"2".as_slice()])?)
                    });
                    add.await.unwrap();
                    let id = s.ask_server("SELECT json(min(id)) FROM passkeys").await;
                    phone.call("passkey.delete", json!({"passkey_id": id})).await;
                }
            }
            assert_eq!(subscribed(&s).await, left, "{how}");
            assert_eq!(subscribed(&other).await.len(), 0, "{how}");
            say(&s.owner(), json!({"channel": "general", "text": "@channel"})).await;
            assert_eq!(service.next_for(2).await, left);
            say(&other.owner(), json!({"channel": "general", "text": "@channel"})).await;
            service.is_quiet().await;
        }
    }

    /// The push service says late that it knows nothing of the browser, and somebody has signed in there again since.
    #[tokio::test]
    async fn the_end_of_an_old_one_leaves_the_new_one() {
        let s = TestServer::start().await;
        let service = Service::start().await;
        let ada = s.member("ada").await;
        service.subscribe(&s.app, &ada, "ada").await;
        let old = s.app.store.read(move |tx| store::subscriptions_of(tx, ada.id)).await.unwrap().remove(0);
        service.subscribe(&s.app, &ada.with_session().await, "ada").await;
        let end = async |one: Subscription| s.app.store.write(move |tx, _| store::end_subscription(tx, &one)).await;
        end(old.clone()).await.unwrap();
        assert_eq!(subscribed(&s).await, ["ada"]);
        end(Subscription { session_id: old.session_id + 1, ..old }).await.unwrap();
        assert_eq!(subscribed(&s).await.len(), 0);
    }

    /// The end of a session is written in another database, and a crash can come in between.
    #[tokio::test]
    async fn before_it_sends_the_server_looks_whether_the_session_is_there() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let mut service = Service::start().await;
        everyone(&s, &other, &service).await;
        let end = "DELETE FROM sessions WHERE id = (SELECT min(id) FROM sessions WHERE account_id =
                   (SELECT id FROM accounts WHERE handle = 'ada'))";
        s.server.accounts.write(move |tx, _| Ok(tx.execute(end, [])?)).await.unwrap();
        say(&s.owner(), json!({"channel": "general", "text": "@channel"})).await;
        assert_eq!(service.next_for(2).await, ["ada-phone", "ben"]);
        soon_subscribed(&s, &["ada-phone", "ben"]).await;
        service.is_quiet().await;
        // Nobody wrote anything there, so the clean-up takes that one.
        assert_eq!(subscribed(&other).await, ["ada-there"]);
        let s = s.restart().await;
        // It is done before the first answer.
        s.nobody().call("server.info", nothing()).await;
        assert_eq!(s.server.at("other").store.read(store::subscribed_sessions).await.unwrap(), [0; 0]);
        assert_eq!(subscribed(&s).await, ["ada-phone", "ben"]);
    }

    #[tokio::test]
    async fn who_is_deactivated_gets_nothing_more() {
        let s = TestServer::start().await;
        let service = Service::start().await;
        let gus = s.member("gus").await;
        service.subscribe(&s.app, &gus, "gus").await;
        let now = s.clock().now();
        s.app.store.write(move |tx, _| store::deactivate(tx, gus.id, now)).await.unwrap();
        assert_eq!(subscribed(&s).await.len(), 0);
    }
}
