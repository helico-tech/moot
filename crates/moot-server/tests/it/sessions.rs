//! What a session and a token do for as long as they work.

use std::time::Duration;

use axum::http::Method;
use moot_api::{Role, UserKind};
use moot_server::auth::{self, Key};
use moot_server::store::{self, NewUser};

use crate::server::{Client, TestServer, nothing};

const DAY: u64 = 86_400;

/// Calls an operation that needs a sign-in: the status, and the `Set-Cookie` of the answer.
async fn boot(client: &Client) -> (u16, Option<String>) {
    let res = client.raw(client.request(Method::POST, "/api/v1/client.boot").json(&nothing())).await;
    (res.status().as_u16(), res.headers().get("set-cookie").map(|v| v.to_str().unwrap().to_string()))
}

/// Else a person would have to sign in again 90 days after they did, though they use moot every day.
#[tokio::test]
async fn whoever_comes_back_in_time_stays_signed_in() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let token = ada.with_token().await;
    let cookie = format!("{}; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000", ada.header("cookie"));
    let used =
        "SELECT json_array(s.last_used_at, t.last_used_at) FROM sessions s, tokens t WHERE s.user_id = t.user_id";

    let start = s.clock().now().0;
    assert_eq!(boot(&ada).await, (200, None), "she has the cookie since just now");
    assert_eq!(boot(&token).await, (200, None));
    assert_eq!(s.ask(used).await, serde_json::json!([start, start]));

    // At most once an hour.
    s.clock().advance(Duration::from_secs(3599));
    assert_eq!((boot(&ada).await, boot(&token).await), ((200, None), (200, None)));
    // The stream has no way to send a cookie, so it counts for nothing.
    s.clock().advance(Duration::from_secs(1));
    ada.events().await;
    assert_eq!(s.ask(used).await, serde_json::json!([start, start]));

    for _ in 0..2 {
        s.clock().advance(Duration::from_secs(89 * DAY));
        assert_eq!(boot(&ada).await, (200, Some(cookie.clone())));
        assert_eq!(boot(&ada).await, (200, None));
        assert_eq!(boot(&token).await, (200, None));
        let now = s.clock().now().0;
        assert_eq!(s.ask(used).await, serde_json::json!([now, now]));
    }
    s.clock().advance(Duration::from_secs(90 * DAY));
    assert_eq!(boot(&ada).await, (401, None));
}

#[tokio::test]
async fn a_call_goes_on_when_its_use_cannot_be_noted() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let stuck = "CREATE TRIGGER stuck BEFORE UPDATE ON sessions BEGIN SELECT raise(ABORT, 'stuck'); END";
    s.app.store.write(move |tx, _| Ok(tx.execute_batch(stuck)?)).await.unwrap();
    s.clock().advance(Duration::from_secs(DAY));
    assert_eq!(boot(&ada).await, (200, None));
}

/// A wrong role would let somebody do what only an admin may.
#[tokio::test]
async fn everyone_is_who_the_database_says() {
    let s = TestServer::start().await;
    let now = s.clock().now();
    for (i, (kind, role)) in [
        (UserKind::Human, Role::Owner),
        (UserKind::Human, Role::Admin),
        (UserKind::Human, Role::Member),
        (UserKind::Bot, Role::Member),
    ]
    .into_iter()
    .enumerate()
    {
        let (session, token) = (auth::hash(&format!("session {i}")), auth::hash(&format!("token {i}")));
        let look = s.app.store.write(move |tx, _| {
            let password_hash = (kind == UserKind::Human).then_some("x");
            let handle = format!("user-{i}");
            let id = store::add_user(tx, &NewUser { kind, handle: &handle, name: "x", role, password_hash }, now)?;
            let keys =
                [store::add_session(tx, id, &session, "", now)?, store::add_token(tx, id, "x", &token, id, now)?];
            Ok((id, keys, store::session_caller(tx, &session, now)?, store::token_caller(tx, &token)?))
        });
        let (id, keys, session, token) = look.await.unwrap();
        let (session, token) = (session.unwrap(), token.unwrap());
        assert_eq!((session.id, session.role, session.key), (id, role, Key::Session(keys[0])));
        assert_eq!((token.id, token.role, token.key), (id, role, Key::Token(keys[1])));
    }
}
