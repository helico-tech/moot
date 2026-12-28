//! What a session and a token do for as long as they work.

use std::time::Duration;

use axum::http::Method;
use moot_api::{May, Role};
use moot_server::auth::{self, Key};

use crate::numbers;
use crate::server::{Client, TestServer, nothing};

const DAY: u64 = 86_400;

/// Calls an operation that needs a sign-in: the status, and the `Set-Cookie` of the answer.
async fn boot(client: &Client) -> (u16, Option<String>) {
    let res = client.raw(client.request(Method::POST, "/test/api/v1/client.boot").json(&nothing())).await;
    (res.status().as_u16(), res.headers().get("set-cookie").map(|v| v.to_str().unwrap().to_string()))
}

/// Else a person would have to sign in again 90 days after they did, though they use moot every day.
#[tokio::test]
async fn whoever_comes_back_in_time_stays_signed_in() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let token = ada.with_token().await;
    let cookie = format!("{}; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000", ada.header("cookie"));
    let used = async || {
        let session = s.ask_server("SELECT json(last_used_at) FROM sessions WHERE account_id = 2").await;
        serde_json::json!([session, s.ask("SELECT ifnull(json(last_used_at), 'null') FROM tokens").await])
    };

    let start = s.clock().now().0;
    assert_eq!(boot(&ada).await, (200, None), "she has the cookie since just now");
    assert_eq!(boot(&token).await, (200, None));
    assert_eq!(used().await, serde_json::json!([start, start]));

    // At most once an hour.
    s.clock().advance(Duration::from_secs(3599));
    assert_eq!((boot(&ada).await, boot(&token).await), ((200, None), (200, None)));
    // The stream has no way to send a cookie, so it counts for nothing.
    s.clock().advance(Duration::from_secs(1));
    ada.events().await;
    assert_eq!(used().await, serde_json::json!([start, start]));

    for _ in 0..2 {
        s.clock().advance(Duration::from_secs(89 * DAY));
        assert_eq!(boot(&ada).await, (200, Some(cookie.clone())));
        assert_eq!(boot(&ada).await, (200, None));
        assert_eq!(boot(&token).await, (200, None));
        let now = s.clock().now().0;
        assert_eq!(used().await, serde_json::json!([now, now]));
    }
    s.clock().advance(Duration::from_secs(90 * DAY));
    assert_eq!(boot(&ada).await, (401, None));
}

#[tokio::test]
async fn a_call_goes_on_when_its_use_cannot_be_noted() {
    let s = numbers::server().await;
    let ada = s.member("ada").await;
    let stuck = "CREATE TRIGGER stuck BEFORE UPDATE ON sessions BEGIN SELECT raise(ABORT, 'stuck'); END";
    s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(stuck)?)).await.unwrap();
    s.clock().advance(Duration::from_secs(DAY));
    let res = ada.raw(ada.request(Method::POST, "/test/api/v1/client.boot").json(&nothing())).await;
    assert_eq!(res.status(), 200);
    assert!(res.headers().get("set-cookie").is_none());
    let lines = numbers::lines_of(res.headers()["x-request-id"].to_str().unwrap()).await;
    let line = lines.iter().find(|line| line["event"] == "db.not_noted").unwrap();
    assert_eq!(line["what"], "session");
    assert!(line["cause"].is_string() && !line.to_string().contains("stuck"));
}

/// A wrong role would let somebody do what only an admin may.
#[tokio::test]
async fn everyone_is_who_the_database_says() {
    let s = TestServer::start().await;
    let other = s.workspace("other").await;
    for role in [Role::Owner, Role::Admin, Role::Member] {
        let handle = format!("{role:?}").to_lowercase();
        let person = s.person(&handle, role).await;
        let headers = |client: &Client| {
            let mut headers = axum::http::HeaderMap::new();
            for name in ["host", "cookie", "authorization", "sec-fetch-site"] {
                if let Some(value) = client.has(name) {
                    headers.insert(name, value.parse().unwrap());
                }
            }
            headers
        };
        let asks = auth::identify(&s.server, Some(&s.app), &headers(&person), auth::Address::here()).await.unwrap();
        let (account, caller) = (asks.account.unwrap(), asks.caller.unwrap());
        assert_eq!((account.id, account.server_admin), (person.account, false));
        assert_eq!((caller.id, caller.workspace, caller.role, caller.person), (person.id, s.app.id, role, role));
        assert_eq!(caller.key, Key::Session(account.session_id().unwrap()));

        // The same person elsewhere: an account, and no more.
        for app in [Some(&other.app), None] {
            let asks = auth::identify(&s.server, app, &headers(&person), auth::Address::here()).await.unwrap();
            assert_eq!((asks.account.unwrap(), asks.caller.is_none()), (account.clone(), true));
        }

        // Only a token that may manage has the role of its person.
        for (may, its) in [(May::Read, Role::Member), (May::Write, Role::Member), (May::Manage, role)] {
            let token = headers(&person.with_token_that(may).await);
            let asks = auth::identify(&s.server, Some(&s.app), &token, auth::Address::here()).await.unwrap();
            let caller = asks.caller.unwrap();
            assert_eq!((asks.account, caller.id, caller.role), (None, person.id, its));
            assert_eq!((caller.may, caller.person, caller.is_bot), (may, role, false));
            assert!(matches!(caller.key, Key::Token(_)));
        }
        let token = headers(&person.with_token().await);
        for app in [Some(&other.app), None] {
            let asks = auth::identify(&s.server, app, &token, auth::Address::here()).await.unwrap();
            assert!(asks.account.is_none() && asks.caller.is_none());
        }
    }
    let bot = s.bot("bot").await;
    assert_eq!(bot.call("client.boot", nothing()).await["me"]["user"]["role"], "member");
}
