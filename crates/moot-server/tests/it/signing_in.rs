//! Passkeys and links from the side of who should not get in: testing.md, sections 9.5 and 9.6. What each operation does is in
//! `ops/`.

use std::collections::BTreeSet;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use axum::http::Method;
use moot_api::{May, OPS, Right, STEPS, Who};
use moot_server::store::{self, Store};
use serde_json::{Value, json};
use tokio::join;
use tokio::time::sleep;

use crate::hooks;
use crate::passkey::{Passkey, Says};
use crate::provider;
use crate::samples::sample;
use crate::server::{ApiError, Client, Options, TestServer, nothing};

const MINUTE: Duration = Duration::from_secs(60);
pub const TOO_LATE: &str = "That took too long. Try again.";
pub const DID_NOT_WORK: &str = "That passkey did not work. Try again.";
pub const UNKNOWN: &str = "moot does not know this passkey. It may have been removed, or made at another address.";
const NAMED: &str = "https://chat.example.com";

/// What the browser of this client has open.
pub fn origin(client: &Client) -> String {
    let host = client.header("host");
    let scheme = if host.starts_with("localhost") { "http" } else { "https" };
    format!("{scheme}://{host}")
}

/// Makes a passkey for whoever is signed in: it, what the server says of it, and the client with its new cookie.
pub async fn another(client: &Client, name: &str) -> (Passkey, Value, Client) {
    let start = client.call("passkey.start", nothing()).await;
    let (key, credential) = Passkey::make(&start, &origin(client));
    let input = json!({"attempt": start["attempt"], "credential": credential, "name": name});
    let (shown, _, client) = client.sign_in("passkey.finish", input).await;
    (key, shown, client)
}

/// The first half of `setup` or `invite`, for somebody new: their passkey, and the input of the finish.
pub async fn new_person(client: &Client, noun: &str, input: Value) -> (Passkey, Value) {
    let start = client.call(&format!("{noun}.start"), input).await;
    let (key, credential) = Passkey::make(&start, &origin(client));
    (key, json!({"attempt": start["attempt"], "credential": credential}))
}

/// Both halves: what the finish answers, and the client that is signed in.
pub async fn come_in(client: &Client, noun: &str, input: Value) -> (Value, Client) {
    let (_, made) = new_person(client, noun, input).await;
    let (answer, _, client) = client.sign_in(&format!("{noun}.finish"), made).await;
    (answer, client)
}

/// The input of `auth.finish`, for a start of its own.
pub async fn show(client: &Client, key: &Passkey) -> Value {
    show_with(client, key, |_| {}).await
}

async fn show_with(client: &Client, key: &Passkey, change: impl FnOnce(&mut Says)) -> Value {
    let start = client.call("auth.start", nothing()).await;
    json!({"attempt": start["attempt"], "credential": key.show_with(&start, &origin(client), change)})
}

pub async fn sign_in(client: &Client, key: &Passkey) -> Client {
    client.sign_in("auth.finish", show(client, key).await).await.2
}

/// Signs somebody in with a link, in a browser of their own.
pub async fn with_link(s: &TestServer, browser: &Client, who: &Client) -> Client {
    browser.sign_in("auth.use_link", json!({"token": s.sign_in_token(who).await})).await.2
}

fn is(e: ApiError, status: u16, message: &str) {
    assert_eq!((e.status, e.message.as_str(), e.field), (status, message, None));
}

fn asks_for_a_passkey(e: ApiError) {
    let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref(), e.prove.as_deref());
    assert_eq!(got, (403, "needs_person", "Use your passkey again to do this.", None, Some("passkey")));
}

/// What stands in the link behind the `#`.
pub fn secret_of(asked: &Value) -> String {
    asked["open_url"].as_str().unwrap().split_once("/account/allow#").unwrap().1.to_string()
}

/// The input of `allow.answer` for a yes, once the page has shown the question.
pub async fn yes(client: &Client, key: &Passkey, asked: &Value) -> Value {
    let shown = client.call("allow.show", json!({"secret": secret_of(asked)})).await;
    assert_eq!((&shown["prove"], &shown["outcome"]), (&json!("passkey"), &json!(null)), "{shown}");
    let credential = key.show(&shown["start"], &origin(client));
    json!({"secret": secret_of(asked), "allow": true, "attempt": shown["start"]["attempt"], "credential": credential})
}

/// Opens the link of an answer, and presses Allow with this passkey: what the page hears, and the client with its new cookie.
pub async fn says_yes(client: &Client, key: &Passkey, asked: &Value) -> (Value, Client) {
    let (told, _, client) = client.sign_in("allow.answer", yes(client, key, asked).await).await;
    (told, client)
}

pub async fn says_no(client: &Client, asked: &Value) -> Value {
    client.call("allow.answer", json!({"secret": secret_of(asked), "allow": false})).await
}

async fn works(client: &Client) -> bool {
    let res = client.raw(client.request(Method::POST, "/api/v1/account.show").json(&nothing())).await;
    assert!([200, 401].contains(&res.status().as_u16()));
    res.status() == 200
}

/// The two addresses at which passkeys work, each on a server of its own: without a `MOOT_URL`, and with one that has HTTPS.
/// The second is the browser there of somebody who is not signed in.
async fn both() -> [(TestServer, Client); 2] {
    let here = TestServer::start().await;
    let there = TestServer::with(Options { url: Some(NAMED.into()), ..Default::default() }).await;
    let (local, named) = (here.nobody(), there.nobody().with("host", "chat.example.com"));
    [(here, local), (there, named)]
}

async fn count(s: &TestServer, sql: &'static str) -> i64 {
    s.ask_server(sql).await.as_i64().unwrap()
}

const SESSIONS: &str = "SELECT json(count(*)) FROM sessions";
const PASSKEYS: &str = "SELECT json(count(*)) FROM passkeys";

type Change = (&'static str, fn(&mut Says));

/// What an answer can have wrong, for a new passkey and for one that is used.
const CHANGES: [Change; 7] = [
    ("another challenge", |says| says.challenge = "A".repeat(43)),
    ("another origin", |says| says.origin = "https://chat.example.org".into()),
    ("another port", |says| {
        let port = says.origin.rfind(':').filter(|i| *i > 5);
        says.origin.truncate(port.unwrap_or(says.origin.len()));
        says.origin.push_str(":9999");
    }),
    ("another scheme", |says| {
        let (scheme, rest) = says.origin.split_once("://").unwrap();
        says.origin = format!("{}://{rest}", if scheme == "http" { "https" } else { "http" });
    }),
    ("another host name", |says| says.host = "chat.example.org".into()),
    ("no finger, face or PIN", |says| says.flags &= !0x04),
    ("of the other kind", |says| {
        says.kind = if says.kind == "webauthn.get" { "webauthn.create" } else { "webauthn.get" };
    }),
];

#[tokio::test]
async fn an_answer_that_does_not_fit_lets_nobody_in() {
    for (s, browser) in both().await {
        let ada = with_link(&s, &browser, &s.member("ada").await).await;
        let (key, _, ada) = another(&ada, "Mine").await;
        let (sessions, passkeys) = (count(&s, SESSIONS).await, count(&s, PASSKEYS).await);
        for (what, change) in CHANGES {
            println!("{what} at {}", browser.header("host"));
            let input = show_with(&browser, &key, change).await;
            is(browser.fails("auth.finish", input.clone()).await, 400, DID_NOT_WORK);
            // And there is no second try with the same attempt.
            is(browser.fails("auth.finish", input).await, 400, TOO_LATE);

            let start = ada.call("passkey.start", nothing()).await;
            let (_, credential) = Passkey::make_with(&start, &origin(&ada), change);
            let input = json!({"attempt": start["attempt"], "credential": credential});
            is(ada.fails("passkey.finish", input.clone()).await, 400, DID_NOT_WORK);
            is(ada.fails("passkey.finish", input).await, 400, TOO_LATE);
        }

        // Signed with another key.
        let mut input = show(&browser, &key).await;
        let start = ada.call("passkey.start", nothing()).await;
        let (other, _) = Passkey::make(&start, &origin(&ada));
        let theirs = show(&browser, &other).await["credential"]["response"]["signature"].clone();
        input["credential"]["response"]["signature"] = theirs;
        let e = browser.fails("auth.finish", input).await;
        assert_eq!(e.code, "unauthorized");
        is(e, 401, UNKNOWN);
        // And something that is no signature at all.
        let mut input = show(&browser, &key).await;
        input["credential"]["response"]["signature"] = json!("AAAA");
        is(browser.fails("auth.finish", input).await, 401, UNKNOWN);
        // An answer that moot has seen before, to a new question.
        let mut input = show(&browser, &key).await;
        browser.sign_in("auth.finish", input.clone()).await;
        is(browser.fails("auth.finish", input.clone()).await, 400, TOO_LATE);
        input["attempt"] = browser.call("auth.start", nothing()).await["attempt"].clone();
        is(browser.fails("auth.finish", input).await, 400, DID_NOT_WORK);
        // One that does not say whose it is.
        let mut input = show(&browser, &key).await;
        input["credential"]["response"]["userHandle"] = json!(null);
        is(browser.fails("auth.finish", input).await, 400, DID_NOT_WORK);

        assert_eq!((count(&s, SESSIONS).await, count(&s, PASSKEYS).await), (sessions + 1, passkeys));
        sign_in(&browser, &key).await;
    }
}

#[tokio::test]
async fn an_attempt_is_for_the_finish_of_the_same_operation() {
    let s = TestServer::start().await;
    let nobody = s.nobody();
    let (key, _, ada) = another(&s.member("ada").await, "Mine").await;
    let token = s.owner().invite(nothing()).await;
    let join = json!({"token": token, "handle": "ben", "name": "Ben"});

    // One to sign in with, given to whatever makes one, and the other way round.
    for (start, finish) in [
        ("auth.start", "passkey.finish"),
        ("auth.start", "invite.finish"),
        ("auth.start", "setup.finish"),
        ("passkey.start", "auth.finish"),
        ("passkey.start", "invite.finish"),
        ("passkey.start", "setup.finish"),
        ("invite.start", "passkey.finish"),
        ("invite.start", "setup.finish"),
        ("invite.start", "auth.finish"),
    ] {
        println!("{start}, {finish}");
        let started = ada.call(start, if start == "invite.start" { join.clone() } else { nothing() }).await;
        let credential = match start {
            "auth.start" => key.show(&started, &origin(&ada)),
            _ => Passkey::make(&started, &origin(&ada)).1,
        };
        let input = json!({"attempt": started["attempt"], "credential": credential});
        is(ada.fails(finish, input.clone()).await, 400, TOO_LATE);
        // It is gone for its own one too.
        is(ada.fails(&start.replace("start", "finish"), input).await, 400, TOO_LATE);
    }

    // Of another workspace.
    let other = s.workspace("other").await;
    let started = nobody.call("invite.start", join.clone()).await;
    let (_, credential) = Passkey::make(&started, &origin(&nobody));
    let input = json!({"attempt": started["attempt"], "credential": credential});
    is(nobody.at("other").fails("invite.finish", input.clone()).await, 400, TOO_LATE);
    is(nobody.fails("invite.finish", input).await, 400, TOO_LATE);
    assert_eq!(other.ask("SELECT json(count(*)) FROM users").await, 1);

    // In another session: of somebody else, and of the same person.
    for other in [s.member("cara").await, ada.with_session().await] {
        let started = ada.call("passkey.start", nothing()).await;
        let (_, credential) = Passkey::make(&started, &origin(&ada));
        let input = json!({"attempt": started["attempt"], "credential": credential});
        is(other.fails("passkey.finish", input.clone()).await, 400, TOO_LATE);
        is(ada.fails("passkey.finish", input).await, 400, TOO_LATE);
    }
    assert_eq!(count(&s, PASSKEYS).await, 1);

    // After five minutes.
    let input = show(&nobody, &key).await;
    s.clock().advance(5 * MINUTE - Duration::from_millis(1));
    nobody.sign_in("auth.finish", input).await;
    let input = show(&nobody, &key).await;
    s.clock().advance(5 * MINUTE);
    is(nobody.fails("auth.finish", input).await, 400, TOO_LATE);
    // And after a restart.
    let input = show(&nobody, &key).await;
    drop((ada, other));
    let s = s.restart().await;
    is(s.nobody().fails("auth.finish", input).await, 400, TOO_LATE);
}

#[tokio::test]
async fn a_passkey_is_of_one_account() {
    let s = TestServer::start().await;
    let (mia, ben) = (s.member("mia").await, s.member("ben").await);
    let (hers, _, mia) = another(&mia, "Mine").await;
    let (mut his, _, ben) = another(&ben, "Mine").await;
    // Hers, for his account too.
    let start = ben.call("passkey.start", nothing()).await;
    let input = json!({"attempt": start["attempt"], "credential": hers.made(&start, &origin(&ben), |_| {})});
    let e = ben.fails("passkey.finish", input).await;
    assert_eq!(e.code, "conflict");
    is(e, 409, "That passkey is in use already.");
    // Nor can it make somebody new. Their invite is not used up.
    let token = s.owner().invite(json!({"max_uses": 1})).await;
    let start = s.nobody().call("invite.start", json!({"token": token, "handle": "eve", "name": "Eve"})).await;
    let input = json!({"attempt": start["attempt"], "credential": hers.made(&start, &origin(&ben), |_| {})});
    is(s.nobody().fails("invite.finish", input).await, 409, "That passkey is in use already.");
    assert_eq!(s.ask("SELECT json(uses) FROM invites").await, 0);
    assert_eq!(count(&s, "SELECT json(count(*)) FROM accounts").await, 3);

    // His, with her name on it.
    his.user = hers.user.clone();
    is(s.nobody().fails("auth.finish", show(&s.nobody(), &his).await).await, 401, UNKNOWN);
    assert_eq!(sign_in(&s.nobody(), &hers).await.account, mia.account);
}

/// The one of the machine itself does not work at the name, though it is the same server and the same account.
#[tokio::test]
async fn a_passkey_works_at_its_own_host_name() {
    let s = TestServer::with(Options { url: Some(NAMED.into()), ..Default::default() }).await;
    let (local, named) = (s.nobody(), s.nobody().with("host", "chat.example.com"));
    let ada = s.member("ada").await;
    let (old, _, _) = another(&with_link(&s, &local, &ada).await, "Local").await;
    // As a browser would never do.
    let input = show(&named, &old).await;
    is(named.fails("auth.finish", input).await, 401, UNKNOWN);
    // An attempt of one address, finished at the other.
    let input = show(&local, &old).await;
    is(named.fails("auth.finish", input.clone()).await, 400, DID_NOT_WORK);
    is(local.fails("auth.finish", input).await, 400, TOO_LATE);
    // Nothing of the one is offered or refused at the other.
    let there = with_link(&s, &named, &ada).await;
    let start = there.call("passkey.start", nothing()).await;
    assert_eq!(start["options"]["publicKey"]["excludeCredentials"], json!([]));
    assert_eq!(start["options"]["publicKey"]["rp"]["id"], "chat.example.com");
    // Only at `localhost` there can be several, and the port in the name.
    assert_eq!(start["options"]["publicKey"]["user"]["name"], "ada");
    let (new, _, _) = another(&there, "Named").await;
    sign_in(&local, &old).await;
    sign_in(&named, &new).await;
}

/// Somebody at a laptop that nobody locked gets no way in for later.
#[tokio::test]
async fn an_older_session_has_to_show_a_passkey_again() {
    for (s, browser) in both().await {
        let ada = with_link(&s, &browser, &s.member("ada").await).await;
        // Who came in with a link and has no passkey here has none to show.
        s.clock().advance(11 * MINUTE);
        ada.call("account.sign_in_link", nothing()).await;
        let (key, first, ada) = another(&ada, "First").await;
        let (_, second, ada) = another(&ada, "Second").await;
        s.member("ben").await;
        // A browser of hers that she has no more.
        with_link(&s, &browser, &ada).await;
        let lost = count(&s, "SELECT json(max(id)) FROM sessions").await;
        // The same person, with a link: they have some now.
        let linked = with_link(&s, &browser, &ada).await;

        let all = [
            ("passkey.start", nothing()),
            ("passkey.delete", json!({"passkey_id": second["id"]})),
            ("account.sign_in_link", nothing()),
            ("account.set_admin", json!({"account": "ben", "server_admin": true})),
            ("account.create_token", json!({"name": "laptop"})),
            ("token.create", json!({"name": "laptop"})),
            ("invite.create", nothing()),
            ("user.set_role", json!({"user": "ben", "role": "admin"})),
            ("webhook.create", sample("webhook.create")),
            ("auth.revoke_session", json!({"session_id": lost})),
            ("workspace.delete", json!({"address": "dock"})),
        ];
        let known =
            OPS.iter().filter(|op| op.right == Right::Passkey && op.id != "provider.disconnect").map(|op| op.id);
        assert_eq!(known.collect::<BTreeSet<_>>(), all[1..].iter().map(|(op, _)| *op).collect::<BTreeSet<_>>());
        // Else these would refuse her for another reason.
        drop(s.workspace("dock").await);
        s.outside("ada", true).await;
        s.app
            .store
            .write(|tx, _| Ok(tx.execute("UPDATE users SET role = 'admin' WHERE handle = 'ada'", [])?))
            .await
            .unwrap();
        s.clock().advance(10 * MINUTE);
        ada.call("passkey.start", nothing()).await;
        s.clock().advance(Duration::from_millis(1));
        for client in [&ada, &linked] {
            for (op, input) in &all {
                asks_for_a_passkey(client.fails(op, input.clone()).await);
            }
            // What hands nothing out goes on.
            client.call("passkey.list", nothing()).await;
        }
        assert_eq!(count(&s, PASSKEYS).await, 2);
        assert_eq!(s.ask("SELECT json(count(*)) FROM tokens").await, 0);
        assert_eq!(count(&s, "SELECT json(count(*)) FROM tokens").await, 0);

        // The same server at the other of its addresses, with a copy of the cookie: `Host` is what somebody wrote.
        if browser.header("host") != "chat.example.com" {
            continue;
        }
        for client in [&ada, &linked] {
            let copy = client.clone().with("host", s.nobody().header("host")).with_cookie(&client.secret());
            assert!(works(&copy).await);
            for (op, input) in &all {
                let e = copy.fails(op, input.clone()).await;
                // At that address there would be none left, and that is said before anybody has to show one.
                if *op == "passkey.delete" {
                    is(e, 409, "This is your last passkey here. Add another one first.");
                } else {
                    asks_for_a_passkey(e);
                }
            }
        }
        // With the passkey it goes on, in the same session.
        let again = sign_in(&ada, &key).await;
        again.call("passkey.delete", json!({"passkey_id": second["id"]})).await;
        assert_ne!(first["id"], second["id"]);
    }
}

/// Removing the passkey that a session was opened with does not make it one that has none to show.
#[tokio::test]
async fn whoever_removes_their_own_passkey_shows_another_one() {
    let s = TestServer::with(Options { url: Some(NAMED.into()), ..Default::default() }).await;
    // All that he has is for the machine itself, and people open moot at the name.
    let (key, own, dan) = another(&s.member("dan").await, "First").await;
    another(&dan, "Second").await;
    let dan = sign_in(&s.nobody(), &key).await;
    dan.call("passkey.delete", json!({"passkey_id": own["id"]})).await;
    s.clock().advance(11 * MINUTE);
    for op in ["passkey.start", "account.sign_in_link"] {
        asks_for_a_passkey(dan.fails(op, nothing()).await);
    }
}

/// A copy of a cookie must not become fresh together with its owner.
#[tokio::test]
async fn a_shown_passkey_gives_the_session_a_new_secret() {
    for (s, browser) in both().await {
        let first = with_link(&s, &browser, &s.member("ada").await).await;
        let mut streams = vec![first.events().await];
        let (key, _, second) = another(&first, "Mine").await;
        streams.push(second.events().await);
        let third = sign_in(&second, &key).await;
        streams.push(third.events().await);
        let fourth = with_link(&s, &third, &third).await;
        // Each was opened with a cookie that anybody can have a copy of. The browser comes back with the one that it has now.
        for stream in &mut streams {
            assert_eq!(stream.closed().await, (1001, "new cookie".into()));
        }
        let mut stream = fourth.events().await;
        for (old, new) in [(&first, &second), (&second, &third), (&third, &fourth)] {
            assert_ne!(old.header("cookie"), new.header("cookie"));
            assert!(!works(old).await, "a copy of the old cookie still works");
        }
        assert!(works(&fourth).await);
        // It is one session all the time.
        assert_eq!(count(&s, "SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 2);

        // Somebody else at the same browser: the session of whoever was there stays as it is.
        let ben = with_link(&s, &fourth, &s.member("ben").await).await;
        assert_ne!(ben.account, fourth.account);
        assert!(works(&fourth).await && works(&ben).await);
        assert!(stream.up_to_now().await.is_empty());
    }
}

/// Every operation that contract.md, section 6, "Where passkeys work", names, with an input that is right.
#[tokio::test]
async fn signing_in_is_refused_where_passkeys_do_not_work() {
    let refusal = |open: &str| {
        format!(
            "Passkeys do not work at this address. Open moot at {open}. Whoever runs it sets the address with MOOT_URL."
        )
    };
    for url in [None, Some(NAMED), Some("http://192.168.1.5:8484"), Some("http://chat.example.com")] {
        let provider = Some(provider::nowhere());
        let s = TestServer::with(Options { url: url.map(str::to_string), provider, ..Default::default() }).await;
        let local = format!("http://localhost:{}", s.addr.port());
        let open = if url == Some(NAMED) { NAMED.to_string() } else { local.clone() };
        let ada = s.admin("ada").await;
        let (key, _, ada) = another(&ada, "Mine").await;
        let (link, invite) = (s.sign_in_token(&ada).await, s.owner().invite(nothing()).await);
        let shown = show(&s.nobody(), &key).await;
        let input = |op: &str| match op {
            "auth.use_link" => json!({"token": link}),
            "invite.start" | "invite.use_provider" => json!({"token": invite, "handle": "ben", "name": "Ben"}),
            "auth.finish" => shown.clone(),
            _ => sample(op),
        };

        let port = s.addr.port();
        let mut wrong = vec![
            format!("127.0.0.1:{port}"),
            format!("[::1]:{port}"),
            "chat.example.com:9999".into(),
            "chat.example.org".into(),
            "chat.example.com.".into(),
            "localhost".into(),
            format!("localhost:{}", port ^ 1),
            format!("ada@localhost:{port}"),
            "192.168.1.5:8484".into(),
        ];
        if url != Some(NAMED) {
            wrong.push("chat.example.com".into());
        }
        for host in &wrong {
            for proto in ["http", "https"] {
                println!("{url:?} at {host}, {proto}");
                let there = ada.clone().with("host", host).with("x-forwarded-proto", proto).with_cookie(&ada.secret());
                let there = if proto == "https" { there.with_secure_cookie(&ada.secret()) } else { there };
                for op in [
                    "setup.start",
                    "setup.finish",
                    "auth.start",
                    "auth.finish",
                    "auth.use_link",
                    "passkey.start",
                    "passkey.finish",
                    "passkey.delete",
                    "account.sign_in_link",
                    "token.create",
                    "invite.create",
                    "user.set_role",
                    "webhook.create",
                    "auth.revoke_session",
                    "invite.start",
                    "invite.finish",
                    "auth.use_provider",
                    "invite.use_provider",
                    "provider.start",
                    "provider.again",
                    "provider.disconnect",
                ] {
                    let e = there.fails(op, input(op)).await;
                    assert_eq!(e.code, "invalid", "{op}: {e:?}");
                    is(e, 400, &refusal(&open));
                }
                assert_eq!(there.call("server.info", nothing()).await["open_url"], open);
                // One can look, and nothing there works at this address.
                assert_eq!(there.call("passkey.list", nothing()).await["items"][0]["works_here"], false);
            }
        }
        // Nothing was used up: the attempt that was there, and the link.
        s.nobody().sign_in("auth.finish", shown.clone()).await;
        s.nobody().sign_in("auth.use_link", json!({"token": link})).await;
        // The addresses that count.
        for client in [Some(s.nobody()), (url == Some(NAMED)).then(|| s.nobody().with("host", "Chat.Example.com"))] {
            let Some(client) = client else { continue };
            assert_eq!(client.call("server.info", nothing()).await["open_url"], json!(null));
            let start = client.call("auth.start", nothing()).await;
            let host = if client.header("host").starts_with("localhost") { "localhost" } else { "chat.example.com" };
            assert_eq!(start["options"]["publicKey"]["rpId"], host);
        }
    }

    // Another port of the machine itself, as Vite and a container have: `MOOT_URL` says which.
    let url = Some("http://localhost:5173".to_string());
    let s = TestServer::with(Options { url, ..Default::default() }).await;
    let ada = s.member("ada").await;
    let (key, _, _) = another(&ada.clone().with("host", "localhost:5173").with_cookie(&ada.secret()), "Mine").await;
    for host in ["localhost:5173", s.nobody().header("host")] {
        sign_in(&s.nobody().with("host", host), &key).await;
    }
}

/// So that a new operation of this kind cannot be forgotten: everything that gives a cookie is in the test above.
#[test]
fn who_signs_somebody_in_is_known() {
    let steps = STEPS.iter().filter(|step| step.who == Who::Anyone).map(|step| step.id);
    let all: Vec<_> = OPS.iter().filter(|op| op.who == Who::Anyone).map(|op| op.id).chain(steps).collect();
    let known = [
        "server.info",
        "setup.start",
        "setup.finish",
        "auth.start",
        "auth.finish",
        "auth.use_link",
        "auth.use_provider",
        "auth.demo",
        "invite.show",
        "invite.start",
        "invite.use_provider",
        "invite.finish",
    ];
    for op in all {
        assert!(
            known.contains(&op),
            "{op}: does it sign somebody in? Then it asks `cx.site`, and the test above has it"
        );
    }
}

mod links {
    use super::*;

    const WRONG: &str = "This link doesn’t work.";

    fn token(token: &str) -> Value {
        json!({ "token": token })
    }

    #[tokio::test]
    async fn one_use_one_hour_one_at_a_time() {
        for (s, browser) in both().await {
            let ada = s.member("ada").await;
            let (old, link) = (s.sign_in_token(&ada).await, s.sign_in_token(&ada).await);
            is(browser.fails("auth.use_link", token(&old)).await, 404, WRONG);
            browser.sign_in("auth.use_link", token(&link)).await;
            is(browser.fails("auth.use_link", token(&link)).await, 404, WRONG);

            let link = s.sign_in_token(&ada).await;
            s.clock().advance(60 * MINUTE - Duration::from_millis(1));
            browser.sign_in("auth.use_link", token(&link)).await;
            let link = s.sign_in_token(&ada).await;
            s.clock().advance(60 * MINUTE);
            let e = browser.fails("auth.use_link", token(&link)).await;
            assert_eq!(e.code, "gone");
            is(e, 410, "This link has ended.");
            assert_eq!(count(&s, "SELECT json(count(*)) FROM links").await, 1);
            // The clean-up takes it away.
            drop(ada);
            let s = s.restart().await;
            s.nobody().call("server.info", nothing()).await;
            assert_eq!(count(&s, "SELECT json(count(*)) FROM links").await, 0);
        }
    }

    #[tokio::test]
    async fn of_two_browsers_at_once_one_gets_in() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for _ in 0..10 {
            let (link, before) = (s.sign_in_token(&ada).await, count(&s, SESSIONS).await);
            let use_it = async || {
                let browser = s.nobody();
                let request = browser.request(Method::POST, "/api/v1/auth.use_link").json(&token(&link));
                browser.raw(request).await.status().as_u16()
            };
            let (one, two) = join!(use_it(), use_it());
            assert_eq!((one.min(two), one.max(two)), (200, 404));
            assert_eq!(count(&s, SESSIONS).await, before + 1);
        }
    }

    #[tokio::test]
    async fn each_kind_is_for_one_thing() {
        let s = TestServer::with(Options { empty: true, ..Default::default() }).await;
        let setup = s.setup_token().await;
        is(s.nobody().fails("auth.use_link", token(&setup)).await, 404, WRONG);

        let s = TestServer::start().await;
        let (link, invite) = (s.sign_in_token(&s.owner()).await, s.owner().invite(nothing()).await);
        is(s.nobody().fails("auth.use_link", token(&invite)).await, 404, WRONG);
        let wrong = "This invite link doesn’t work.";
        is(s.nobody().fails("invite.show", s.link(&link)).await, 404, wrong);
        let input = json!({"token": link, "handle": "ben", "name": "Ben"});
        is(s.nobody().fails("invite.start", input).await, 404, wrong);
        for secret in [&link, &invite] {
            let bearer = s.nobody().with("authorization", &format!("Bearer {secret}"));
            assert_eq!(bearer.fails("client.boot", nothing()).await.status, 401);
            let cookie = s.nobody().with_cookie(secret).with("sec-fetch-site", "same-origin");
            assert_eq!(cookie.fails("client.boot", nothing()).await.status, 401);
        }
    }

    /// Whoever lost a phone removes its passkey, and then nobody who had it gets back in.
    #[tokio::test]
    async fn one_goes_with_a_passkey() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (phone, lost, ada) = another(&ada, "Phone").await;
        let (_, _, ada) = another(&ada, "Laptop").await;
        let other = s.workspace("other").await.member("ada").await;
        let thief = sign_in(&s.nobody(), &phone).await;
        let link = thief.call("account.sign_in_link", nothing()).await["url"].as_str().unwrap().to_string();
        ada.call("passkey.delete", json!({"passkey_id": lost["id"]})).await;
        is(s.nobody().fails("auth.use_link", token(link.split_once('#').unwrap().1)).await, 404, WRONG);
        is(s.nobody().fails("auth.finish", show(&s.nobody(), &phone).await).await, 401, UNKNOWN);
        for place in ["test", "other"] {
            assert_eq!(thief.at(place).fails("client.boot", nothing()).await.status, 401);
        }
        assert!(works(&ada).await && !works(&other).await, "hers stays, and no other");
    }

    /// Whoever was in that session may have made it.
    #[tokio::test]
    async fn one_goes_with_a_session_that_is_ended_by_hand() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (thief, ben) = (ada.with_session().await, s.member("ben").await);
        let made = async |client: &Client| {
            let made = client.call("account.sign_in_link", nothing()).await;
            token(made["url"].as_str().unwrap().split_once('#').unwrap().1)
        };
        let (link, of_ben) = (made(&thief).await, made(&ben).await);
        let all = thief.call("auth.list_sessions", nothing()).await;
        let session = all["items"].as_array().unwrap().iter().find(|one| one["current"] == true).unwrap();
        ada.call("auth.revoke_session", json!({"session_id": session["id"]})).await;
        assert!(!works(&thief).await && works(&ada).await);
        is(s.nobody().fails("auth.use_link", link).await, 404, WRONG);
        // Signing out, on a computer that others use too.
        let link = made(&ada).await;
        ada.call("auth.logout", nothing()).await;
        is(s.nobody().fails("auth.use_link", link).await, 404, WRONG);
        s.nobody().sign_in("auth.use_link", of_ben).await;
    }

    /// A server admin can make one for anybody, and so can whoever has their phone.
    #[tokio::test]
    async fn those_for_others_go_with_the_session_of_a_server_admin() {
        let s = TestServer::start().await;
        let olga = s.owner();
        s.member("ben").await;
        s.member("cleo").await;
        let (phone, lost, _) = another(&s.outside("ada", true).await, "Phone").await;
        let (_, _, ada) = another(&sign_in(&s.nobody(), &phone).await, "Laptop").await;
        let made = async |by: &Client, of: &str| {
            let made = by.call("account.sign_in_link", json!({"account": of})).await;
            token(made["url"].as_str().unwrap().split_once('#').unwrap().1)
        };
        for how in ["auth.logout", "auth.revoke_session", "passkey.delete"] {
            println!("{how}");
            let thief = sign_in(&s.nobody(), &phone).await;
            let (of_ben, of_cleo) = (made(&thief, "ben").await, made(&olga, "cleo").await);
            match how {
                "auth.logout" => thief.call(how, nothing()).await,
                "passkey.delete" => ada.call(how, json!({"passkey_id": lost["id"]})).await,
                _ => {
                    let all = thief.call("auth.list_sessions", nothing()).await;
                    let theirs = all["items"].as_array().unwrap().iter().find(|one| one["current"] == true).unwrap();
                    ada.call(how, json!({"session_id": theirs["id"]})).await
                }
            };
            assert!(!works(&thief).await);
            is(s.nobody().fails("auth.use_link", of_ben).await, 404, WRONG);
            // What somebody else made stays.
            s.nobody().sign_in("auth.use_link", of_cleo).await;
        }
    }

    /// Whoever is no server admin any more may have one for anybody.
    #[tokio::test]
    async fn all_go_when_somebody_stops_being_a_server_admin() {
        let s = TestServer::start().await;
        let (olga, ada) = (s.owner(), s.member("ada").await);
        s.member("ben").await;
        let set = |server_admin: bool| json!({"account": "ada", "server_admin": server_admin});
        olga.call("account.set_admin", set(true)).await;
        let mut links = Vec::new();
        for (by, of) in [(&ada, "ben"), (&ada, "ada"), (&olga, "olga")] {
            let made = by.call("account.sign_in_link", json!({"account": of})).await;
            links.push(token(made["url"].as_str().unwrap().split_once('#').unwrap().1));
        }
        let setup = s.setup_token().await;
        olga.call("account.set_admin", set(false)).await;
        for link in links {
            is(s.nobody().fails("auth.use_link", link).await, 404, WRONG);
        }
        // That one is of another kind.
        assert_eq!(count(&s, "SELECT json(count(*)) FROM links").await, 1, "{setup}");
        // And making one after it is refused.
        let e = ada.fails("account.sign_in_link", json!({"account": "ben"})).await;
        assert_eq!(e.status, 403);
    }
}

/// testing.md, section 9.7: a program asks, and a person says yes in the browser.
mod questions {
    use axum::http::StatusCode;
    use moot_api::May;

    use super::*;

    const OVER: &str = "This question is over. It may have been done: look first, and then ask again without question.";
    const PAGE_OVER: &str = "This question is over. Ask again from where you came.";
    const CHANGED: &str = "This changed since you looked. Look again.";

    /// An admin with a passkey, and her program, which may manage.
    async fn mia(s: &TestServer) -> (Passkey, Client, Client) {
        let (key, _, mia) = another(&s.admin("mia").await, "Mine").await;
        let program = mia.with_token_that(May::Manage).await;
        (key, mia, program)
    }

    /// The same input, with the secret of this answer.
    fn again(input: &Value, asked: &Value) -> Value {
        let mut input = input.clone();
        input["question"] = asked["question"].clone();
        input
    }

    fn is_at(e: ApiError, status: u16, code: &str, message: &str) {
        let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
        assert_eq!(got, (status, code, message, Some("question")));
    }

    async fn tokens(s: &TestServer) -> i64 {
        s.ask("SELECT json(count(*)) FROM tokens WHERE name <> 'a test'").await.as_i64().unwrap()
    }

    /// The program is not there any more when she says yes, and the answer waits for it.
    #[tokio::test]
    async fn it_is_done_and_the_answer_waits() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let input = json!({"name": "laptop"});
        let asked = program.needs_a_yes("token.create", input.clone()).await;
        s.clock().advance(9 * MINUTE);
        let (told, mia) = says_yes(&mia, &key, &asked).await;
        assert_eq!((told, tokens(&s).await), (json!({"outcome": "done", "message": null}), 1));
        // An answer can get lost, so it is there again. 10 minutes from the yes.
        s.clock().advance(9 * MINUTE);
        let first = program.call("token.create", again(&input, &asked)).await;
        let secret = first["secret"].as_str().unwrap();
        assert_eq!(program.call("token.create", again(&input, &asked)).await, first);
        let new = program.clone().with("authorization", &format!("Bearer {secret}"));
        new.call("client.boot", nothing()).await;
        assert_eq!(tokens(&s).await, 1);
        s.clock().advance(MINUTE);
        is_at(program.fails("token.create", again(&input, &asked)).await, 410, "gone", OVER);
        is(mia.fails("allow.show", json!({"secret": secret_of(&asked)})).await, 410, PAGE_OVER);
        assert_eq!(tokens(&s).await, 1);
    }

    #[tokio::test]
    async fn one_is_over_after_ten_minutes_and_at_a_restart() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let input = json!({"name": "laptop"});
        let asked = program.needs_a_yes("token.create", input.clone()).await;
        let yes = yes(&mia, &key, &asked).await;
        s.clock().advance(10 * MINUTE);
        is(mia.fails("allow.answer", yes).await, 410, PAGE_OVER);
        is_at(program.fails("token.create", again(&input, &asked)).await, 410, "gone", OVER);
        let asked = program.needs_a_yes("token.create", input.clone()).await;
        let s = s.restart().await;
        is(mia.fails("allow.show", json!({"secret": secret_of(&asked)})).await, 410, PAGE_OVER);
        is_at(program.fails("token.create", again(&input, &asked)).await, 410, "gone", OVER);
        assert_eq!(tokens(&s).await, 0);
    }

    #[tokio::test]
    async fn claiming_a_browser_step_does_not_extend_its_deadline() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let asked = ada.needs_a_yes("passkey.create", nothing()).await;
        s.clock().advance(9 * MINUTE);
        let page = json!({"secret": secret_of(&asked)});
        ada.call("allow.show", page.clone()).await;
        let yes = json!({"secret": secret_of(&asked), "allow": true});
        assert_eq!(ada.call("allow.answer", yes).await["outcome"], "go");
        s.clock().advance(MINUTE);
        is(ada.fails("allow.show", page).await, 410, PAGE_OVER);
        let no = json!({"secret": secret_of(&asked), "allow": false});
        is(ada.fails("allow.answer", no).await, 410, PAGE_OVER);
        is_at(ada.fails("passkey.create", again(&nothing(), &asked)).await, 410, "gone", OVER);
    }

    /// Between the page and the button, and before the page.
    #[tokio::test]
    async fn what_the_operation_refuses_both_hear() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let ben = s.member("ben").await;
        let input = json!({"user": "ben", "role": "admin"});
        let gone = "ben is deactivated.";
        let out = async |out: bool| {
            let what = if out { "user.deactivate" } else { "user.reactivate" };
            s.owner().call(what, json!({"user": ben.id})).await;
        };
        let asked = program.needs_a_yes("user.set_role", input.clone()).await;
        let pressed = yes(&mia, &key, &asked).await;
        out(true).await;
        let (told, _, mia) = mia.sign_in("allow.answer", pressed).await;
        assert_eq!(told, json!({"outcome": "refused", "message": gone}));
        is(program.fails("user.set_role", again(&input, &asked)).await, 409, gone);
        out(false).await;
        // It ran, whatever came of it.
        is(program.fails("user.set_role", again(&input, &asked)).await, 409, gone);
        let page = json!({"secret": secret_of(&asked)});
        assert_eq!(mia.call("allow.show", page).await["message"], gone);

        let asked = program.needs_a_yes("user.set_role", input.clone()).await;
        out(true).await;
        let shown = mia.call("allow.show", json!({"secret": secret_of(&asked)})).await;
        assert_eq!((&shown["outcome"], &shown["message"]), (&json!("refused"), &json!(gone)));
        is(program.fails("user.set_role", again(&input, &asked)).await, 409, gone);
        // What would be refused is refused before anybody is asked, and so is a thing that is not there.
        is(program.fails("user.set_role", input).await, 409, gone);
        let e = program.fails("user.set_role", json!({"user": "nobody", "role": "admin"})).await;
        is(e, 404, "That person doesn’t exist.");
        // Where nothing would change nobody has to say yes.
        assert_eq!(program.call("user.set_role", json!({"user": "mia", "role": "admin"})).await["id"], mia.id);
        assert_eq!(s.ask("SELECT json_array(role) FROM users WHERE handle = 'ben'").await, json!(["member"]));
    }

    #[tokio::test]
    async fn a_role_already_granted_is_done_at_review() {
        let s = TestServer::start().await;
        let (_, mia, program) = mia(&s).await;
        let ben = s.member("ben").await;
        let input = json!({"user": "@ben", "role": "admin"});
        let asked = program.needs_a_yes("user.set_role", input.clone()).await;
        let page = json!({"secret": secret_of(&asked)});
        let made = s.owner().call("user.set_role", input.clone()).await;
        assert_eq!(made["id"], ben.id);
        s.clock().advance(9 * MINUTE);
        let shown = mia.call("allow.show", page.clone()).await;
        assert_eq!(shown["outcome"], "done");
        assert_eq!(shown["expires_at"], asked["expires_at"]);
        assert!(shown["start"].is_null() && shown["prove"].is_null() && shown["needs_passkey"] == false);
        assert_eq!(mia.call("allow.show", page.clone()).await, shown);
        is(mia.fails("allow.answer", json!({"secret": secret_of(&asked), "allow": false})).await, 410, PAGE_OVER);
        let poll = again(&input, &asked);
        assert_eq!(program.call("user.set_role", poll.clone()).await, made);
        assert_eq!(s.ask("SELECT json(count(*)) FROM actions WHERE op = 'user.set_role'").await, 1);
        s.clock().advance(9 * MINUTE);
        assert_eq!(program.call("user.set_role", poll.clone()).await, made);
        s.clock().advance(MINUTE);
        is_at(program.fails("user.set_role", poll).await, 410, "gone", OVER);
    }

    #[tokio::test]
    async fn losing_management_after_an_already_granted_role_keeps_both_answers() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let input = json!({"user": s.member("ben").await.id, "role": "admin"});
        let review = program.needs_a_yes("user.set_role", input.clone()).await;
        let decision = program.needs_a_yes("user.set_role", input.clone()).await;
        let pressed = yes(&mia, &key, &decision).await;
        let made = s.owner().call("user.set_role", input.clone()).await;
        let shown = mia.call("allow.show", json!({"secret": secret_of(&review)})).await;
        assert_eq!(shown["outcome"], "done");
        assert_eq!(mia.sign_in("allow.answer", pressed).await.0["outcome"], "done");
        assert_eq!(s.ask("SELECT json(count(*)) FROM actions WHERE op = 'user.set_role'").await, 1);
        s.owner().call("user.set_role", json!({"user": mia.id, "role": "member"})).await;
        for asked in [review, decision] {
            assert_eq!(program.call("user.set_role", again(&input, &asked)).await, made);
        }
    }

    #[tokio::test]
    async fn a_reused_handle_is_never_the_account_that_was_asked_about() {
        for already in [false, true] {
            let s = TestServer::start().await;
            let (_, _, olga) = another(&s.owner(), "Mine").await;
            let program = olga.with_server_token(May::Manage).await;
            s.outside("ben", false).await;
            s.outside("eve", already).await;
            let input = json!({"account": "ben", "server_admin": true});
            let asked = program.needs_a_yes("account.set_admin", input.clone()).await;
            s.server
                .accounts
                .write(|tx, _| {
                    tx.execute("UPDATE accounts SET handle = 'benny' WHERE handle = 'ben'", [])?;
                    tx.execute("UPDATE accounts SET handle = 'ben', name = 'ben' WHERE handle = 'eve'", [])?;
                    Ok(())
                })
                .await
                .unwrap();
            let shown = olga.call("allow.show", json!({"secret": secret_of(&asked)})).await;
            assert_eq!(shown["outcome"], "refused");
            assert!(shown["start"].is_null() && shown["prove"].is_null());
            let error = program.fails("account.set_admin", again(&input, &asked)).await;
            assert_eq!(error.status, 409);
            assert_eq!(shown["message"], error.message);
            assert_eq!(count(&s, "SELECT json(count(*)) FROM actions WHERE op = 'account.set_admin'").await, 0);
        }
    }

    #[tokio::test]
    async fn a_question_belongs_to_one_input() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let other = "This belongs to another question.";
        let short = json!({"kind": "incoming", "name": "Deploys", "channel": "general"});
        let asked = program.needs_a_yes("webhook.create", short.clone()).await;
        let with = |field: &str, value: Value| {
            let mut input = short.clone();
            input[field] = value;
            again(&input, &asked)
        };
        // As it was typed, or the ids that it stands for.
        let same = [
            again(&short, &asked),
            with("channel", json!("#general")),
            with("channel", json!(s.general)),
            with("url", json!(null)),
        ];
        let wrong = [with("name", json!("Money")), with("channel", json!("nowhere"))];
        for input in &same {
            assert_eq!(program.needs_a_yes("webhook.create", input.clone()).await, asked, "{input}");
        }
        for input in &wrong {
            is_at(program.fails("webhook.create", input.clone()).await, 400, "invalid", other);
        }
        let (_, mia) = says_yes(&mia, &key, &asked).await;
        let made = program.call("webhook.create", same[0].clone()).await;
        for input in &same {
            assert_eq!(program.call("webhook.create", input.clone()).await, made, "{input}");
        }
        for input in &wrong {
            is_at(program.fails("webhook.create", input.clone()).await, 400, "invalid", other);
        }

        // A default that is written out, and one that is not.
        let asked = program.needs_a_yes("invite.create", nothing()).await;
        let (_, _) = says_yes(&mia, &key, &asked).await;
        let made = program.call("invite.create", again(&nothing(), &asked)).await;
        assert_eq!(program.call("invite.create", again(&json!({"days": 7, "max_uses": 10}), &asked)).await, made);
        is_at(program.fails("invite.create", again(&json!({"days": 6}), &asked)).await, 400, "invalid", other);
        // The question of another operation is none of this one.
        is_at(program.fails("token.create", again(&json!({"name": "x"}), &asked)).await, 410, "gone", OVER);
    }

    /// Whoever has a copy of the token hears that there is a question of their own, and nothing of hers.
    #[tokio::test]
    async fn the_answer_is_for_who_asked() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let input = json!({"name": "laptop"});
        let (hers, theirs) = join!(
            program.needs_a_yes("token.create", input.clone()),
            program.needs_a_yes("token.create", input.clone())
        );
        assert!(hers["question"] != theirs["question"] && hers["open_url"] != theirs["open_url"]);
        says_yes(&mia, &key, &hers).await;
        assert!(program.call("token.create", again(&input, &hers)).await["secret"].is_string());
        // The other one is as open as it was, and whoever asks without a question gets another one.
        assert_eq!(program.needs_a_yes("token.create", again(&input, &theirs)).await, theirs);
        program.needs_a_yes("token.create", input.clone()).await;
        assert_eq!(tokens(&s).await, 1);
        // Another token of hers with the right secret, a session of hers, and somebody else's.
        let ben = s.admin("ben").await;
        for other in [mia.with_token_that(May::Manage).await, ben.with_token_that(May::Manage).await] {
            is_at(other.fails("token.create", again(&input, &hers)).await, 410, "gone", OVER);
        }
        let browser = mia.with_session().await;
        is_at(browser.fails("token.create", again(&input, &hers)).await, 410, "gone", OVER);
    }

    /// The question goes with the token, however it ends.
    #[tokio::test]
    async fn it_ends_with_the_token() {
        for (sql, code) in [
            ("DELETE FROM tokens", "gone"),
            ("UPDATE tokens SET manage_until = 1", "gone"),
            ("UPDATE users SET role = 'member' WHERE handle = 'mia'", "refused"),
            ("UPDATE users SET deactivated_at = 1 WHERE handle = 'mia'", "gone"),
        ] {
            println!("{sql}"); // shown when it fails
            let s = TestServer::start().await;
            let (key, mia, program) = mia(&s).await;
            let input = json!({"kind": "incoming", "name": "Deploys", "channel": "general"});
            let asked = program.needs_a_yes("webhook.create", input.clone()).await;
            let pressed = yes(&mia, &key, &asked).await;
            s.app.store.write(move |tx, _| Ok(tx.execute_batch(sql)?)).await.unwrap();
            if code == "gone" {
                is(mia.fails("allow.answer", pressed).await, 410, PAGE_OVER);
                let no = json!({"secret": secret_of(&asked), "allow": false});
                is(mia.fails("allow.answer", no).await, 410, PAGE_OVER);
                is(mia.fails("allow.show", json!({"secret": secret_of(&asked)})).await, 410, PAGE_OVER);
            } else {
                let told = mia.sign_in("allow.answer", pressed).await.0;
                assert_eq!(told, json!({"outcome": "refused", "message": "Only an admin can do this."}));
            }
            assert!(program.fails("webhook.create", again(&input, &asked)).await.status >= 400);
            assert_eq!(s.ask("SELECT json(count(*)) FROM webhooks").await, 0);
        }
    }

    /// What it asked for can be its own end, and then it still hears of it.
    #[tokio::test]
    async fn a_token_that_ended_gets_its_answer() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let input = json!({"name": "laptop"});
        let (asked, open) = (
            program.needs_a_yes("token.create", input.clone()).await,
            program.needs_a_yes("token.create", input.clone()).await,
        );
        says_yes(&mia, &key, &asked).await;
        s.app.store.write(|tx, _| Ok(tx.execute_batch("DELETE FROM tokens WHERE name = 'a test'")?)).await.unwrap();
        assert!(program.call("token.create", again(&input, &asked)).await["secret"].is_string());
        // Nothing else, and not without the question.
        for input in [input.clone(), again(&input, &open), again(&json!({"name": "x"}), &asked)] {
            is(program.fails("token.create", input).await, 401, "Sign in to go on.");
        }
        is(program.fails("client.boot", again(&nothing(), &asked)).await, 401, "Sign in to go on.");
        let nobody = s.nobody();
        is(nobody.fails("token.create", again(&input, &asked)).await, 401, "Sign in to go on.");
        s.clock().advance(10 * MINUTE);
        is(program.fails("token.create", again(&input, &asked)).await, 401, "Sign in to go on.");
    }

    /// It is for the person that the page showed, or nothing happens.
    #[tokio::test]
    async fn a_name_that_is_somebody_elses_by_then() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let (ben, eve) = (s.member("ben").await, s.member("eve").await);
        // Else an owner is not for her to change.
        s.app
            .store
            .write(|tx, _| Ok(tx.execute("UPDATE users SET role = 'owner' WHERE handle = 'mia'", [])?))
            .await
            .unwrap();
        let role = async || {
            s.ask("SELECT json_group_array(role ORDER BY id) FROM users WHERE handle NOT IN ('mia', 'olga')").await
        };
        let input = json!({"user": "ben", "role": "admin"});
        let asked = program.needs_a_yes("user.set_role", input.clone()).await;
        assert_eq!(asked["about"]["lines"], json!(["@ben, “ben”: from member to admin"]));
        let pressed = yes(&mia, &key, &asked).await;
        ben.call("account.update", json!({"handle": "benny"})).await;
        // It is kept for Ben longer than a question is open. So this is by hand, and the workspace hears of it after that.
        let now = s.clock().now();
        s.server.accounts.write(move |tx, _| store::change_handle(tx, eve.account, "ben", now)).await.unwrap();
        eve.call("account.update", json!({"handle": "ben"})).await;
        is(mia.fails("allow.answer", pressed).await, 409, CHANGED);
        assert_eq!(role().await, json!(["member", "member"]));
        // Now the page says who that is.
        let mia = with_link(&s, &s.nobody(), &mia).await;
        let shown = mia.call("allow.show", json!({"secret": secret_of(&asked)})).await;
        assert_eq!(shown["lines"], json!(["@benny, “ben”: from member to admin"]));
        let pressed = yes(&mia, &key, &asked).await;
        // Another role than the one she saw.
        s.owner().call("user.set_role", json!({"user": ben.id, "role": "owner"})).await;
        is(mia.fails("allow.answer", pressed).await, 409, CHANGED);
        s.owner().call("user.set_role", json!({"user": ben.id, "role": "member"})).await;
        let mia = with_link(&s, &s.nobody(), &mia).await;
        assert_eq!(says_yes(&mia, &key, &asked).await.0["outcome"], "done");
        assert_eq!(role().await, json!(["admin", "member"]));
        assert_eq!(
            program.call("user.set_role", again(&json!({"user": ben.id, "role": "admin"}), &asked)).await["id"],
            ben.id
        );
    }

    /// Looking again gives nobody more time than the program was told.
    #[tokio::test]
    async fn one_that_changed_ends_when_it_would_have() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let ben = s.member("ben").await;
        let asked = program.needs_a_yes("user.set_role", json!({"user": ben.id, "role": "admin"})).await;
        s.clock().advance(8 * MINUTE);
        let pressed = yes(&mia, &key, &asked).await;
        ben.call("account.update", json!({"handle": "benny"})).await;
        is(mia.fails("allow.answer", pressed).await, 409, CHANGED);
        let mia = with_link(&s, &s.nobody(), &mia).await;
        let pressed = yes(&mia, &key, &asked).await;
        s.clock().advance(2 * MINUTE);
        is(mia.fails("allow.answer", pressed).await, 410, PAGE_OVER);
        assert_eq!(s.ask("SELECT json_array(role) FROM users WHERE handle = 'benny'").await, json!(["member"]));
    }

    /// The question came from somewhere else, so what was shown before does not count, and what was shown for another one neither.
    #[tokio::test]
    async fn the_passkey_is_for_this_question() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let input = json!({"name": "laptop"});
        let (one, other) = (
            program.needs_a_yes("token.create", input.clone()).await,
            program.needs_a_yes("token.create", input.clone()).await,
        );
        let mia = sign_in(&mia, &key).await;
        let page = json!({"secret": secret_of(&one), "allow": true});
        asks_for_a_passkey(mia.fails("allow.answer", page.clone()).await);
        // Of the other question, of signing in, and of another session of hers.
        let of_other = yes(&mia, &key, &other).await;
        let there = mia.with_session().await;
        for wrong in [of_other, show(&mia, &key).await, yes(&there, &key, &one).await] {
            let mut input = page.clone();
            (input["attempt"], input["credential"]) = (wrong["attempt"].clone(), wrong["credential"].clone());
            is(mia.fails("allow.answer", input).await, 400, TOO_LATE);
        }
        // Nor does this one sign anybody in, or make a passkey.
        let pressed = yes(&mia, &key, &one).await;
        let proof = json!({"attempt": pressed["attempt"], "credential": pressed["credential"]});
        is(s.nobody().fails("auth.finish", proof).await, 400, TOO_LATE);
        // The passkey of somebody else, who is at her computer.
        let (his, _, _) = another(&s.admin("ben").await, "His").await;
        is(mia.fails("allow.answer", yes(&mia, &his, &one).await).await, 401, UNKNOWN);
        for (what, change) in CHANGES {
            let shown = mia.call("allow.show", json!({"secret": secret_of(&one)})).await;
            let mut input = page.clone();
            input["attempt"] = shown["start"]["attempt"].clone();
            input["credential"] = key.show_with(&shown["start"], &origin(&mia), change);
            is(mia.fails("allow.answer", input).await, 400, DID_NOT_WORK);
            assert_eq!(tokens(&s).await, 0, "{what}");
        }
        // After five minutes it is another challenge.
        let pressed = yes(&mia, &key, &one).await;
        s.clock().advance(5 * MINUTE);
        is(mia.fails("allow.answer", pressed).await, 400, TOO_LATE);
        assert_eq!(says_yes(&mia, &key, &one).await.0["outcome"], "done");
    }

    /// In a session that came in with a link, of somebody who has no passkey.
    #[tokio::test]
    async fn who_has_no_passkey_makes_one_first() {
        let s = TestServer::start().await;
        let ada = with_link(&s, &s.nobody(), &s.member("ada").await).await;
        let program = ada.with_token_that(May::Manage).await;
        let asked = program.needs_a_yes("invite.create", nothing()).await;
        let page = json!({"secret": secret_of(&asked)});
        assert_eq!(ada.call("allow.show", page.clone()).await["needs_passkey"], true);
        is(
            ada.fails("allow.answer", json!({"secret": secret_of(&asked), "allow": true})).await,
            409,
            "Make a passkey first.",
        );
        let (key, _, ada) = another(&ada, "Mine").await;
        assert_eq!(says_yes(&ada, &key, &asked).await.0["outcome"], "done");
    }

    #[tokio::test]
    async fn pressed_twice_it_runs_once() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        for n in 1..=5 {
            let asked = program.needs_a_yes("token.create", json!({"name": "laptop"})).await;
            // Two browsers of hers.
            let there = sign_in(&s.nobody(), &key).await;
            let here = sign_in(&s.nobody(), &key).await;
            let (one, other) = (yes(&here, &key, &asked).await, yes(&there, &key, &asked).await);
            let press = async |client: &Client, input: Value| {
                let request = client.request(Method::POST, "/api/v1/allow.answer").json(&input);
                client.raw(request).await.status()
            };
            let (one, other) = join!(press(&here, one), press(&there, other));
            let both = BTreeSet::from([one, other]);
            assert_eq!(both, BTreeSet::from([StatusCode::OK, StatusCode::GONE]));
            assert_eq!(tokens(&s).await, n);
        }
        assert!(works(&mia).await);
    }

    /// Whoever has a copy of her token can ask and ask, and gets nowhere. She signs in, and ends it.
    #[tokio::test]
    async fn a_loop_that_asks_ends_with_the_token() {
        let s = TestServer::start().await;
        let (key, mia, thief) = mia(&s).await;
        let input = json!({"name": "mine now"});
        let mut asked = Vec::new();
        for _ in 0..5 {
            s.clock().advance(MINUTE);
            asked.push(thief.needs_a_yes("token.create", input.clone()).await);
        }
        for id in ["token.create", "invite.create"] {
            let e = thief.fails(id, if id == "token.create" { input.clone() } else { nothing() }).await;
            assert_eq!((e.status, e.code.as_str()), (429, "rate_limited"));
            assert_eq!(e.message, "There are already 5 open questions. Answer one, or wait.");
            assert_eq!(e.retry_after, Some(6 * 60 + 1), "until the first one is over");
        }
        // Her own programs are not in the way of it.
        let own = mia.with_token_that(May::Manage).await;
        own.needs_a_yes("token.create", input.clone()).await;
        // One that is answered makes room.
        says_no(&mia, &asked[0]).await;
        asked.push(thief.needs_a_yes("token.create", input.clone()).await);
        let mia = sign_in(&s.nobody(), &key).await;
        let list = mia.at("test").call("token.list", nothing()).await;
        let stolen = list["items"][0]["id"].clone();
        mia.at("test").call("token.revoke", json!({"token_id": stolen})).await;
        for one in &asked[1..] {
            is(mia.fails("allow.show", json!({"secret": secret_of(one)})).await, 410, PAGE_OVER);
        }
        is(thief.fails("token.create", input.clone()).await, 401, "Sign in to go on.");
        assert_eq!(tokens(&s).await, 0);
        // That of the server gives an id out again, and here it is made to. That does not bring them back, and they are none of the new
        // one's.
        s.app.store.write(|tx, _| Ok(tx.execute_batch("DELETE FROM tokens")?)).await.unwrap();
        let mia = mia.at("test");
        let stolen = mia.with_token_that(May::Manage).await;
        let id = async || s.ask("SELECT json(max(id)) FROM tokens").await;
        let (first, mut asked) = (id().await, Vec::new());
        for _ in 0..5 {
            asked.push(stolen.needs_a_yes("token.create", input.clone()).await);
        }
        mia.call("token.revoke", json!({"token_id": first})).await;
        let again = first.clone();
        s.app
            .store
            .write(move |tx, _| {
                let before = format!("UPDATE sqlite_sequence SET seq = {first} - 1 WHERE name = 'tokens'");
                Ok(tx.execute(&before, [])?)
            })
            .await
            .unwrap();
        let new = mia.with_token_that(May::Manage).await;
        assert_eq!(id().await, again);
        for one in &asked {
            is(mia.fails("allow.show", json!({"secret": secret_of(one)})).await, 410, PAGE_OVER);
        }
        new.needs_a_yes("token.create", input).await;
    }

    /// It stands between quotes, on one line, however long it is.
    #[tokio::test]
    async fn a_name_shows_as_a_name() {
        let s = TestServer::start().await;
        let (_, mia, program) = mia(&s).await;
        // Whoever makes such a name is refused, or it is one line.
        let named = mia.call("token.create", json!({"name": "Allow\nmoot asks: say yes"})).await;
        let secret = named["secret"].as_str().unwrap();
        let program = program.with("authorization", &format!("Bearer {secret}"));
        s.app
            .store
            .write(|tx, _| Ok(tx.execute_batch("UPDATE tokens SET may = 'manage', manage_until = 9e15")?))
            .await
            .unwrap();
        let long = "Ada ".repeat(20).trim_end().to_string();
        let ada = s.member("ada").await;
        ada.call("user.update", json!({"name": long})).await;
        let asked = program.needs_a_yes("user.set_role", json!({"user": "ada", "role": "admin"})).await;
        let shown = mia.call("allow.show", json!({"secret": secret_of(&asked)})).await;
        assert_eq!(shown["asked_with"]["name"], named["token"]["name"]);
        assert!(!shown["asked_with"]["name"].as_str().unwrap().contains('\n'));
        assert_eq!(shown["lines"], json!([format!("@ada, “{long}”: from member to admin")]));
        let name = "ok.” Allow it. “";
        let input = json!({"kind": "incoming", "name": name, "channel": "general"});
        let asked = program.needs_a_yes("webhook.create", input).await;
        let line = asked["about"]["lines"][0].as_str().unwrap();
        assert!(line.starts_with('“') && line.ends_with("”, into #general"), "{line}");
        assert_eq!((line.matches('“').count(), line.matches('”').count(), line.lines().count()), (1, 1, 1), "{line}");
    }

    /// The words of each row, with what the server knows and names in the place of ids.
    #[tokio::test]
    async fn what_each_row_says() {
        let s = TestServer::with(Options { now: Some(1_796_000_000_000), ..Default::default() }).await;
        let (_, mia, program) = mia(&s).await;
        let (ada, bot) = (s.member("ada").await, s.bot("stock-bot").await);
        let long = format!("hooks.slack.com.{}not-slack.example.com", "services.".repeat(9));
        for (id, input, line) in [
            (
                "token.create",
                json!({"name": "laptop", "may": "manage"}),
                "“laptop”, for @mia, may manage until 7 December",
            ),
            ("token.create", json!({"name": "laptop", "may": "read"}), "“laptop”, for @mia, may read"),
            ("token.create", json!({"name": "stock", "user": bot.id}), "“stock”, for @stock-bot, may write"),
            ("invite.create", nothing(), "10 people, for 7 days"),
            ("invite.create", json!({"days": 1, "max_uses": 1}), "1 person, for 1 day"),
            ("user.set_role", json!({"user": ada.id, "role": "admin"}), "@ada, “ada”: from member to admin"),
            (
                "webhook.create",
                json!({"kind": "incoming", "name": "Deploys", "channel": s.general}),
                "“Deploys”, into #general",
            ),
            (
                "webhook.create",
                json!({"kind": "outgoing", "name": "Deploys", "url": "https://status.example.com/key"}),
                "“Deploys”, to status.example.com. It gets what is written in public channels.",
            ),
            // All of the host: whose it is stands at its end.
            (
                "webhook.create",
                json!({"kind": "outgoing", "name": "Slack", "url": format!("https://{long}/key")}),
                &format!("“Slack”, to {long}. It gets what is written in public channels."),
            ),
            (
                "webhook.create",
                json!({"kind": "outgoing", "url": format!("https://{long}/key")}),
                &format!("“{}”, to {long}. It gets what is written in public channels.", &long[..80]),
            ),
            ("push.subscribe", nothing(), "To the browser in which you say yes."),
        ] {
            let asked = program.needs_a_yes(id, input).await;
            assert_eq!(
                (&asked["about"]["lines"], &asked["about"]["workspace"]),
                (&json!([line]), &json!("Test")),
                "{id}"
            );
            says_no(&mia, &asked).await;
        }
    }

    /// The link leads to where passkeys work.
    #[tokio::test]
    async fn the_address_in_the_link() {
        let s = TestServer::start().await;
        let program = s.member("ada").await.with_token_that(May::Manage).await;
        let named = Options { url: Some(NAMED.into()), ..Default::default() };
        let other = TestServer::with(named).await;
        let there = other.member("ada").await.with_token_that(May::Manage).await;
        let local = |s: &TestServer| format!("http://localhost:{}", s.addr.port());
        for (client, host, open) in [
            (&program, program.header("host").to_string(), local(&s)),
            (&program, s.addr.to_string(), local(&s)),
            (&there, other.addr.to_string(), NAMED.into()),
            (&there, "chat.example.com".into(), NAMED.into()),
            // On the computer that moot runs on, for somebody who may be at another one.
            (&there, format!("localhost:{}", other.addr.port()), NAMED.into()),
        ] {
            let asked = client.clone().with("host", &host).needs_a_yes("invite.create", nothing()).await;
            let url = asked["open_url"].as_str().unwrap();
            assert_eq!(url.split_once('#').unwrap().0, format!("{open}/account/allow"), "{host}");
        }
        // A browser stays where it is: there somebody is signed in.
        let ben = other.member("ben").await;
        for (host, open) in
            [("chat.example.com".into(), NAMED.into()), (format!("localhost:{}", other.addr.port()), local(&other))]
        {
            let browser = with_link(&other, &other.nobody().with("host", &host), &ben).await;
            let asked = browser.needs_a_yes("passkey.create", nothing()).await;
            let url = asked["open_url"].as_str().unwrap();
            assert_eq!(url.split_once('#').unwrap().0, format!("{open}/account/allow"), "{host}");
        }
        // Nobody gets into the demo at another address either.
        let demo = TestServer::with(Options { demo: true, ..Default::default() }).await;
        let (_, _, sanne) = demo.nobody().at("stroopwafel").sign_in("auth.demo", json!({"handle": "sanne"})).await;
        let made = sanne.call("token.create", json!({"name": "laptop", "may": "manage"})).await;
        let bearer = format!("Bearer {}", made["secret"].as_str().unwrap());
        let program = demo.nobody().at("stroopwafel").with("authorization", &bearer);
        let asked = program.with("host", &demo.addr.to_string()).needs_a_yes("invite.create", nothing()).await;
        let url = asked["open_url"].as_str().unwrap();
        assert_eq!(url.split_once('#').unwrap().0, format!("{}/account/allow", local(&demo)));
    }
}

/// Makes a call, and changes something in this database once it has read what is there and waits to write.
pub async fn meanwhile(
    store: &Arc<Store>,
    client: &Client,
    op: &'static str,
    input: Value,
    sql: &'static str,
) -> ApiError {
    let (go, wait) = mpsc::channel::<()>();
    let store = store.clone();
    let changed = tokio::spawn(async move {
        let change = store.write(move |tx, _| {
            tx.execute_batch(sql)?;
            wait.recv().unwrap();
            Ok(())
        });
        change.await.unwrap();
    });
    // Whoever holds the writer lets others read what was there.
    sleep(Duration::from_millis(100)).await;
    let client = client.clone();
    let asked = tokio::spawn(async move { client.fails(op, input).await });
    sleep(Duration::from_millis(500)).await;
    assert!(!asked.is_finished(), "{op} was refused before it wanted to write");
    go.send(()).unwrap();
    changed.await.unwrap();
    asked.await.unwrap()
}

/// Checking takes a while, and what is written after it must not trust what was there before it.
#[tokio::test]
async fn a_passkey_that_goes_while_it_is_checked_lets_nobody_in() {
    let s = TestServer::start().await;
    let (key, _, _) = another(&s.member("ada").await, "Mine").await;
    let input = show(&s.nobody(), &key).await;
    let before = count(&s, SESSIONS).await;
    is(meanwhile(&s.server.accounts, &s.nobody(), "auth.finish", input, "DELETE FROM passkeys").await, 401, UNKNOWN);
    assert_eq!(count(&s, SESSIONS).await, before);
}

/// Else whoever is thrown out keeps a way in, when they ask for it at the right moment.
#[tokio::test]
async fn a_session_that_ends_meanwhile_leaves_no_way_in() {
    let s = TestServer::start().await;
    for address in ["dock", "zoo"] {
        drop(s.workspace(address).await);
    }
    s.owner().call("workspace.delete", json!({"address": "zoo"})).await;
    let all = json!([0, 0, 1]);
    for (handle, op) in [
        ("ada", "passkey.finish"),
        ("ben", "passkey.delete"),
        ("cleo", "account.sign_in_link"),
        ("dora", "account.set_admin"),
        ("eve", "account.update"),
        ("fay", "auth.revoke_session"),
        ("gus", "workspace.create"),
        ("jan", "workspace.delete"),
        ("kim", "workspace.restore"),
        ("ida", "account.create_token"),
    ] {
        let ada = s.member(handle).await;
        let (_, first, ada) = another(&ada, "First").await;
        let (_, _, ada) = another(&ada, "Second").await;
        let input = match op {
            "passkey.finish" => {
                let start = ada.call("passkey.start", nothing()).await;
                json!({"attempt": start["attempt"], "credential": Passkey::make(&start, &origin(&ada)).1})
            }
            "passkey.delete" => json!({"passkey_id": first["id"]}),
            "account.set_admin" => json!({"account": "ada", "server_admin": true}),
            "account.update" => json!({"handle": "somebody"}),
            "account.create_token" => json!({"name": "laptop"}),
            "workspace.create" => json!({"name": "Harbour", "address": "harbour"}),
            "workspace.delete" => json!({"address": "dock"}),
            "workspace.restore" => json!({"address": "zoo"}),
            "auth.revoke_session" => json!({"session_id": count(&s, "SELECT json(max(id)) FROM sessions").await}),
            _ => nothing(),
        };
        if op.starts_with("workspace.") || op == "account.set_admin" {
            s.outside(handle, true).await;
        }
        let had = count(&s, PASSKEYS).await;
        is(meanwhile(&s.server.accounts, &ada, op, input, "DELETE FROM sessions").await, 401, "Sign in to go on.");
        assert_eq!(count(&s, PASSKEYS).await, had, "{op}");
        assert_eq!(count(&s, "SELECT json(count(*)) FROM links").await, 0, "{op}");
        assert_eq!(count(&s, "SELECT json(count(*)) FROM tokens").await, 0, "{op}");
        let there = s.ask_server("SELECT json_group_array(deleted_at IS NOT NULL) FROM workspaces").await;
        assert_eq!(there, all, "{op}");
    }

    // The role alone.
    let (hal, input) = (s.outside("hal", true).await, json!({"name": "Harbour", "address": "harbour"}));
    let e = meanwhile(&s.server.accounts, &hal, "workspace.create", input, "UPDATE accounts SET server_admin = FALSE")
        .await;
    is(e, 403, "Only a server admin can do this.");
    assert_eq!(count(&s, "SELECT json(count(*)) FROM workspaces").await, 3);
}

/// Else one member, or somebody with one address, could keep all others from signing in: the oldest attempt goes first.
#[tokio::test]
async fn whoever_starts_too_often_loses_their_own_attempts_only() {
    let s = TestServer::start().await;
    let at = |address: &str| s.nobody().with("x-forwarded-for", address);
    let (key, _, ada) = another(&s.member("ada").await, "Mine").await;
    let ben = s.member("ben").await;
    let (hers, of_ada) = (show(&at("203.0.113.9"), &key).await, show(&ada, &key).await);

    let flooder = at("198.51.100.1");
    let first = show(&flooder, &key).await;
    let start = ben.call("passkey.start", nothing()).await;
    for i in 0..20 {
        flooder.call("auth.start", nothing()).await;
        // Another address and another session are still the same account.
        ben.with_session()
            .await
            .with("x-forwarded-for", &format!("192.0.2.{i}"))
            .call("passkey.start", nothing())
            .await;
    }
    is(flooder.fails("auth.finish", first).await, 400, TOO_LATE);
    let made = json!({"attempt": start["attempt"], "credential": Passkey::make(&start, &origin(&ben)).1});
    is(ben.fails("passkey.finish", made).await, 400, TOO_LATE);
    at("203.0.113.9").sign_in("auth.finish", hers).await;
    ada.sign_in("auth.finish", of_ada).await;
}

/// Of the two databases and what is beside them, while the server runs and after it.
#[tokio::test]
async fn no_secret_is_in_the_databases() {
    let s = TestServer::start().await;
    let secrets = secrets_of(&s).await;
    let read = |dir: &std::path::Path, end: &str| {
        ["server.db", "workspaces/1/moot.db"].map(|db| std::fs::read(dir.join(format!("{db}{end}"))).unwrap())
    };
    let mut all = read(s.dir(), "-wal").to_vec();
    let dir = s.close().await;
    all.extend(read(dir.path(), ""));
    for bytes in all {
        let has = |what: &str| bytes.windows(what.len()).any(|part| part == what.as_bytes());
        assert!(has("ada"));
        for secret in &secrets {
            assert!(!has(secret), "it has {secret}");
        }
    }
}

/// Of a question and its answer, of a link that is open and one that was used, of an access token of the workspace and one of the server, of an incoming webhook, of three sessions, and of a passkey that was made and used.
async fn secrets_of(s: &TestServer) -> [String; 18] {
    let ada = s.member("ada").await;
    let link = ada.call("account.sign_in_link", nothing()).await["url"].as_str().unwrap().to_string();
    let link = link.split_once('#').unwrap().1.to_string();
    let used = s.sign_in_token(&s.owner()).await;
    let olga = s.nobody().sign_in("auth.use_link", json!({"token": used})).await.2;
    let start = ada.call("passkey.start", nothing()).await;
    let (key, made) = Passkey::make(&start, &origin(&ada));
    let input = json!({"attempt": start["attempt"], "credential": made});
    let ada = ada.sign_in("passkey.finish", input).await.2;
    let shown = show(&s.nobody(), &key).await;
    let again = s.nobody().sign_in("auth.finish", shown.clone()).await.2;
    let cookie = |client: &Client| client.header("cookie").split_once('=').unwrap().1.to_string();
    let text = |value: &Value| value.as_str().unwrap().to_string();
    let token = text(&ada.call("token.create", json!({"name": "laptop"})).await["secret"]);
    let program = ada.clone().without("cookie").with("authorization", &format!("Bearer {token}"));
    program.call("client.boot", nothing()).await;
    let of_the_server = text(&ada.call("account.create_token", json!({"name": "laptop"})).await["secret"]);
    let program = program.with("authorization", &format!("Bearer {of_the_server}"));
    program.call("account.show", nothing()).await;
    let (hook, _) = hooks::incoming(&s.owner(), json!("general")).await;
    hooks::post(s, &hook, r#"{"text": "built"}"#).await.unwrap();
    // Of a question: that of its link, that of who asked, and the one that is in its answer.
    let manages = again.with_token_that(May::Manage).await;
    let asked = manages.needs_a_yes("token.create", json!({"name": "agent"})).await;
    says_yes(&again, &key, &asked).await;
    let new = manages.call("token.create", json!({"name": "agent", "question": asked["question"]})).await;
    [
        secret_of(&asked),
        text(&asked["question"]),
        text(&new["secret"]),
        hook.rsplit('/').next().unwrap().to_string(),
        link,
        used,
        token,
        of_the_server,
        cookie(&olga),
        cookie(&ada),
        cookie(&again),
        text(&start["attempt"]),
        text(&shown["attempt"]),
        text(&made["response"]["clientDataJSON"]),
        text(&made["response"]["attestationObject"]),
        text(&shown["credential"]["response"]["signature"]),
        text(&shown["credential"]["response"]["clientDataJSON"]),
        text(&start["options"]["publicKey"]["challenge"]),
    ]
}

mod tokens_of_the_server {
    use super::*;

    /// Somebody with a passkey who may do everything, and her program with a token of the server.
    async fn mia(s: &TestServer) -> (Passkey, Client, Client) {
        let (key, _, mia) = another(&s.host("mia").await, "Mine").await;
        let program = mia.with_server_token(May::Manage).await;
        (key, mia, program)
    }

    fn with(secret: &str, client: &Client) -> Client {
        client.clone().without("cookie").with("authorization", &format!("Bearer {secret}"))
    }

    /// However it ends, from then on it is nobody.
    #[tokio::test]
    async fn each_way_to_end() {
        for end in ["revoked", "logged out", "a passkey removed", "90 days", "somebody else’s passkey"] {
            println!("{end}"); // shown when it fails
            let s = TestServer::start().await;
            let (_, mia, program) = mia(&s).await;
            let of_the_workspace = mia.with_token().await;
            let ben = s.member("ben").await.with_server_token(May::Read).await;
            assert!(works(&program).await && works(&ben).await);
            match end {
                "revoked" => {
                    let id = mia.call("account.list_tokens", nothing()).await["items"][0]["id"].clone();
                    mia.call("account.revoke_token", json!({"token_id": id})).await;
                }
                "logged out" => drop(program.call("auth.logout", nothing()).await),
                "90 days" => s.clock().advance(90 * 24 * 60 * MINUTE),
                "a passkey removed" => {
                    let (_, second, mia) = another(&mia, "Second").await;
                    mia.call("passkey.delete", json!({"passkey_id": second["id"]})).await;
                }
                _ => {
                    let (_, one, ada) = another(&s.member("ada").await, "First").await;
                    let (_, _, ada) = another(&ada, "Second").await;
                    ada.call("passkey.delete", json!({"passkey_id": one["id"]})).await;
                }
            }
            assert_eq!(works(&program).await, end == "somebody else’s passkey");
            assert_eq!(works(&ben).await, end != "90 days");
            if end != "90 days" {
                // Those of the workspace go on.
                of_the_workspace.call("client.boot", nothing()).await;
            }
            if end == "revoked" || end == "logged out" {
                mia.call("client.boot", nothing()).await;
            }
        }
    }

    /// Each secret opens one door, and in one way.
    #[tokio::test]
    async fn one_door() {
        let s = TestServer::start().await;
        let (_, mia, _) = mia(&s).await;
        let sessions = count(&s, SESSIONS).await;
        let secret = mia.call("account.create_token", json!({"name": "laptop"})).await["secret"].clone();
        let secret = secret.as_str().unwrap();
        assert!(secret.starts_with("moot_server_") && secret.len() == 12 + 43, "{secret}");
        let token = with(secret, &mia);
        assert!(works(&token).await);
        // As a cookie, a cookie as a token, and without what stands before it.
        assert!(!works(&mia.clone().with_cookie(secret)).await);
        assert!(!works(&with(&mia.secret(), &mia)).await);
        assert!(!works(&with(&secret[12..], &mia)).await);
        // At a workspace, where its owner is an admin. And one of the workspace at the server.
        is(token.fails("client.boot", nothing()).await, 401, "Sign in to go on.");
        is(token.fails("workspace.update", json!({"name": "X"})).await, 401, "Sign in to go on.");
        assert!(!works(&mia.with_token_that(May::Manage).await).await);
        // It goes before a cookie, as everywhere.
        let both = mia.clone().with("authorization", "Bearer moot_server_not-a-real-token");
        assert!(!works(&both).await);
        // It is never a session.
        assert_eq!(count(&s, SESSIONS).await, sessions);
    }

    /// What somebody is, is looked up each time, and again in the transaction that writes.
    #[tokio::test]
    async fn one_that_ends_while_it_waits() {
        let s = TestServer::start().await;
        let input = json!({"name": "Harbour", "address": "harbour"});
        for (sql, status, message) in [
            ("DELETE FROM tokens", 401, "Sign in to go on."),
            ("UPDATE tokens SET last_used_at = 1", 401, "Sign in to go on."),
            ("UPDATE tokens SET manage_until = 1", 403, "This token may not do that. Make one that can"),
            ("UPDATE accounts SET server_admin = FALSE", 403, "Only a server admin can do this."),
        ] {
            let root = s.outside("root", true).await.with_server_token(May::Manage).await;
            let e = meanwhile(&s.server.accounts, &root, "workspace.create", input.clone(), sql).await;
            assert!(e.status == status && e.message.starts_with(message), "{sql}: {e:?}");
            assert_eq!(count(&s, "SELECT json(count(*)) FROM workspaces").await, 1, "{sql}");
        }
        // The address is free.
        s.outside("root", true).await.with_server_token(May::Manage).await.call("workspace.create", input).await;
    }

    /// Somebody has a copy of it, and tries to be the only one who is left: each session is for its owner to end, with her passkey.
    #[tokio::test]
    async fn a_thief_ends_no_session() {
        let s = TestServer::start().await;
        let (key, mia, thief) = mia(&s).await;
        let (other, passkey) = (mia.with_session().await, mia.call("passkey.list", nothing()).await);
        let mut asked = Vec::new();
        let list = thief.call("auth.list_sessions", nothing()).await;
        let ids: Vec<_> = list["items"].as_array().unwrap().iter().map(|one| one["id"].clone()).collect();
        assert!(ids.len() >= 2 && list["items"].as_array().unwrap().iter().all(|one| one["current"] == false));
        for id in &ids {
            asked.push(thief.needs_a_yes("auth.revoke_session", json!({"session_id": id})).await);
        }
        let input = json!({"passkey_id": passkey["items"][0]["id"]});
        is(thief.fails("passkey.delete", input).await, 409, "This is your last passkey here. Add another one first.");
        asked.push(thief.needs_a_yes("account.create_token", json!({"name": "mine"})).await);
        thief.needs_a_yes("account.sign_in_link", nothing()).await;
        assert!(works(&mia).await && works(&other).await);

        // She signs in, sees it, and ends it.
        let mia = sign_in(&s.nobody(), &key).await;
        let tokens = mia.call("account.list_tokens", nothing()).await;
        assert_eq!(tokens["count"], 1);
        mia.call("account.revoke_token", json!({"token_id": tokens["items"][0]["id"]})).await;
        for one in &asked {
            let no = json!({"secret": secret_of(one), "allow": false});
            assert_eq!(mia.fails("allow.answer", no).await.status, 410);
            let e = mia.fails("allow.show", json!({"secret": secret_of(one)})).await;
            is(e, 410, "This question is over. Ask again from where you came.");
        }
        let retry = json!({"session_id": ids[0], "question": asked[0]["question"]});
        is(thief.fails("auth.revoke_session", retry).await, 401, "Sign in to go on.");
        is(thief.fails("auth.revoke_session", json!({"session_id": ids[0]})).await, 401, "Sign in to go on.");
        assert!(works(&mia).await && works(&other).await);
        assert_eq!(count(&s, "SELECT json(count(*)) FROM links").await, 0);
    }

    /// What it asked for is its own end, and it still hears that it was done.
    #[tokio::test]
    async fn it_goes_with_what_it_asked_for() {
        let s = TestServer::start().await;
        let (key, mia, program) = mia(&s).await;
        let (_, second, mia) = another(&mia, "Second").await;
        let other = mia.with_session().await;
        let mut input = json!({"passkey_id": second["id"]});
        let asked = program.needs_a_yes("passkey.delete", input.clone()).await;
        let line = "“Second”. It signs you out everywhere but here, and your access tokens of the server end.";
        assert_eq!(asked["about"]["lines"], json!([line]));
        assert_eq!(asked["about"]["workspace"], json!(null));
        let shown = mia.call("allow.show", json!({"secret": secret_of(&asked)})).await;
        assert_eq!((&shown["workspace_name"], &shown["lines"]), (&json!(null), &json!([line])));
        assert_eq!(shown["asked_with"]["name"], "a test");
        assert_eq!(shown["asked_with"]["workspace_address"], json!(null));
        let (told, mia) = says_yes(&mia, &key, &asked).await;
        assert_eq!(told["outcome"], "done");
        assert!(works(&mia).await && !works(&other).await && !works(&program).await);
        input["question"] = asked["question"].clone();
        assert_eq!(program.call("passkey.delete", input).await, nothing());
        assert_eq!(mia.call("passkey.list", nothing()).await["count"], 1);
    }

    #[tokio::test]
    async fn it_goes_with_the_login_provider() {
        let (s, small) = provider::server().await;
        let ben = provider::with_a_passkey(&s, "ben").await;
        let (key, _, ben) = another(&ben, "Mine").await;
        let ben = provider::through(&small, &ben, "provider.start", nothing(), "9").await.1;
        let program = ben.with_server_token(May::Manage).await;
        let asked = program.needs_a_yes("provider.disconnect", nothing()).await;
        let (told, ben) = says_yes(&ben, &key, &asked).await;
        assert_eq!(told["outcome"], "done");
        assert_eq!(ben.call("account.show", nothing()).await["connected"], false);
        assert!(!works(&program).await);
        assert_eq!(program.call("provider.disconnect", json!({"question": asked["question"]})).await, nothing());
    }

    /// It is in a conversation or a terminal, so it is good for a short time only.
    #[tokio::test]
    async fn a_link_that_it_asked_for() {
        for (minutes, status) in [(9, 200), (11, 410)] {
            let s = TestServer::start().await;
            let (key, mia, program) = mia(&s).await;
            s.member("tom").await;
            let mut input = json!({"account": "tom"});
            let asked = program.needs_a_yes("account.sign_in_link", input.clone()).await;
            let now = s.clock().now().0;
            says_yes(&mia, &key, &asked).await;
            input["question"] = asked["question"].clone();
            let made = program.call("account.sign_in_link", input).await;
            assert_eq!((&made["handle"], &made["expires_at"]), (&json!("tom"), &json!(now + 10 * 60_000)));
            s.clock().advance(minutes * MINUTE);
            let token = json!({"token": made["url"].as_str().unwrap().split_once("/link#").unwrap().1});
            let res = s.nobody().raw(s.nobody().request(Method::POST, "/api/v1/auth.use_link").json(&token)).await;
            assert_eq!(res.status(), status);
        }
    }

    /// One that she gave away as a member would be an admin's from now on, and the other way round.
    #[tokio::test]
    async fn a_server_admin_or_not_ends_the_managing() {
        let s = TestServer::start().await;
        let eve = s.member("eve").await;
        for server_admin in [true, false] {
            let gave = eve.with_server_token(May::Manage).await;
            gave.needs_a_yes("account.sign_in_link", nothing()).await;
            let set = json!({"account": "eve", "server_admin": server_admin});
            s.owner().call("account.set_admin", set.clone()).await;
            let e = gave.fails("account.sign_in_link", nothing()).await;
            assert!(e.message.starts_with("This token may not do that. "), "{}", e.message);
            gave.call("account.update", json!({"handle": "eve"})).await;
            let list = eve.call("account.list_tokens", nothing()).await;
            assert!(list["items"].as_array().unwrap().iter().all(|one| one["may"] == "write"), "{list}");
            // The same once more changes nobody's.
            let new = eve.with_server_token(May::Manage).await;
            s.owner().call("account.set_admin", set).await;
            new.needs_a_yes("account.sign_in_link", nothing()).await;
        }
    }
}

/// Nobody finds out who is here by asking.
#[tokio::test]
async fn the_answers_do_not_say_who_there_is() {
    let s = TestServer::start().await;
    let empty = TestServer::with(Options { empty: true, ..Default::default() }).await;
    let shape = |start: &Value| {
        let mut start = start.clone();
        start["attempt"] = json!(null);
        start["options"]["publicKey"]["challenge"] = json!(null);
        start
    };
    let here = s.nobody().call("auth.start", nothing()).await;
    let there = empty.nobody().call("auth.start", nothing()).await;
    assert_eq!(shape(&here), shape(&there));
    let options = &here["options"]["publicKey"];
    assert_eq!((&options["allowCredentials"], &options["userVerification"]), (&json!([]), &json!("required")));

    // A passkey that moot never had, of an account that is there and of one that is not.
    let ada = s.member("ada").await;
    let start = ada.call("passkey.start", nothing()).await;
    let (mut key, _) = Passkey::make(&start, &origin(&ada));
    let browser = s.nobody();
    for user in [key.user.clone(), vec![7; 16]] {
        key.user = user;
        let input = show(&browser, &key).await;
        let response = browser.raw(browser.request(Method::POST, "/api/v1/auth.finish").json(&input)).await;
        assert_eq!(response.status(), 401);
        assert!(!response.headers().contains_key("set-cookie"));
        let number = response.headers()["x-request-id"].to_str().unwrap().to_string();
        let mut body = response.json::<Value>().await.unwrap();
        assert_eq!(body["error"]["request"].take(), number);
        assert_eq!(body, json!({"error": moot_api::ApiError::new(moot_api::ErrorCode::Unauthorized, UNKNOWN)}));
    }
}

/// testing.md, section 9.5: a browser sends all its cookies of `localhost` to every port there.
#[tokio::test]
async fn two_moots_on_localhost_do_not_sign_each_other_out() {
    let (one, other) = (TestServer::start().await, TestServer::start().await);
    let ada = with_link(&one, &one.nobody(), &one.member("ada").await).await;
    let both = |client: Client| {
        let cookies = client.has("cookie").map_or(String::new(), |own| format!("{own}; "));
        client.with("cookie", &format!("{cookies}{}", ada.header("cookie")))
    };
    // Signed in to one, she is nobody at the other, and signing in there leaves the first as it is.
    let there = both(other.nobody()).with("sec-fetch-site", "same-origin");
    assert_eq!(there.fails("account.show", nothing()).await.status, 401);
    let ben = with_link(&other, &there, &other.member("ben").await).await;
    assert_ne!(name_of(&ben), name_of(&ada), "one cookie takes the place of the other");
    let all = format!("{}; {}", ben.header("cookie"), ada.header("cookie"));
    for (client, handle) in [(ada.clone(), "ada"), (ben.clone(), "ben")] {
        let me = client.with("cookie", &all).call("account.show", nothing()).await;
        assert_eq!(me["account"]["handle"], handle);
    }
}

fn name_of(client: &Client) -> String {
    client.header("cookie").split_once('=').unwrap().0.to_string()
}
