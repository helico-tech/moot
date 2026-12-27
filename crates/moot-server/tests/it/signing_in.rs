//! Passkeys and links from the side of who should not get in: testing.md, sections 9.5 and 9.6. What each operation does is in
//! `ops/`.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use axum::http::Method;
use moot_api::{OPS, STEPS, Who};
use moot_server::store::Store;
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
    let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
    assert_eq!(got, (403, "forbidden", "Use your passkey again to do this.", Some("session")));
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
        // The same person, with a link: they have some now.
        let linked = with_link(&s, &browser, &ada).await;

        let all = [
            ("passkey.start", nothing()),
            ("passkey.delete", json!({"passkey_id": second["id"]})),
            ("account.sign_in_link", nothing()),
            ("account.set_admin", json!({"account": "ada", "server_admin": true})),
            ("token.create", json!({"name": "laptop"})),
        ];
        // Else that one would refuse her for another reason.
        s.outside("ada", true).await;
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

        // The same server at the other of its addresses, with a copy of the cookie: `Host` is what somebody wrote.
        if browser.header("host") != "chat.example.com" {
            continue;
        }
        for client in [&ada, &linked] {
            let copy = client.clone().with("host", s.nobody().header("host")).with_cookie(&client.secret());
            assert!(works(&copy).await);
            for (op, input) in &all {
                asks_for_a_passkey(copy.fails(op, input.clone()).await);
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
        let ada = s.member("ada").await;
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
    for (handle, op) in [
        ("ada", "passkey.finish"),
        ("ben", "passkey.delete"),
        ("cleo", "account.sign_in_link"),
        ("dora", "account.set_admin"),
        ("eve", "account.update"),
        ("fay", "auth.revoke_session"),
        ("gus", "workspace.create"),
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
            "workspace.create" => json!({"name": "Harbour", "address": "harbour"}),
            "auth.revoke_session" => json!({"session_id": 1}),
            _ => nothing(),
        };
        if ["account.set_admin", "workspace.create"].contains(&op) {
            s.outside(handle, true).await;
        }
        let had = count(&s, PASSKEYS).await;
        is(meanwhile(&s.server.accounts, &ada, op, input, "DELETE FROM sessions").await, 401, "Sign in to go on.");
        assert_eq!(count(&s, PASSKEYS).await, had, "{op}");
        assert_eq!(count(&s, "SELECT json(count(*)) FROM links").await, 0, "{op}");
        assert_eq!(count(&s, "SELECT json(count(*)) FROM workspaces").await, 1, "{op}");
    }

    // The role alone. Nobody can take a workspace away again, and it holds its address for ever.
    let (hal, input) = (s.outside("hal", true).await, json!({"name": "Harbour", "address": "harbour"}));
    let e =
        meanwhile(&s.server.accounts, &hal, "workspace.create", input, "UPDATE accounts SET server_admin = 0").await;
    is(e, 403, "Only a server admin can do this.");
    assert_eq!(count(&s, "SELECT json(count(*)) FROM workspaces").await, 1);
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
    let dir = s.stop().await;
    // Whoever reads it last closes it, and only then all is in the file: here what looks who gets a push for the last message.
    let wal = ["server.db-wal", "workspaces/1/moot.db-wal"].map(|name| dir.path().join(name));
    while wal.iter().any(|file| file.exists()) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    all.extend(read(dir.path(), ""));
    for bytes in all {
        let has = |what: &str| bytes.windows(what.len()).any(|part| part == what.as_bytes());
        assert!(has("ada"));
        for secret in &secrets {
            assert!(!has(secret), "it has {secret}");
        }
    }
}

/// Of a link that is open and one that was used, of an access token, of an incoming webhook, of three sessions, and of a passkey that was made and used.
async fn secrets_of(s: &TestServer) -> [String; 14] {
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
    let (hook, _) = hooks::incoming(&s.owner(), json!("general")).await;
    hooks::post(s, &hook, r#"{"text": "built"}"#).await.unwrap();
    [
        hook.rsplit('/').next().unwrap().to_string(),
        link,
        used,
        token,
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
    let known = s.nobody().fails("auth.finish", show(&s.nobody(), &key).await).await;
    key.user = vec![7; 16];
    let unknown = s.nobody().fails("auth.finish", show(&s.nobody(), &key).await).await;
    assert_eq!(known, unknown);
    is(known, 401, UNKNOWN);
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
