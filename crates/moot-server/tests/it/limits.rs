//! Who asks too often has to wait. The buckets themselves are tested beside them, in `limits.rs`.

use moot_api::May;
use serde_json::{Value, json};

use crate::samples::sample;
use crate::server::{Client, Options, TestServer, nothing};
use crate::{hooks, mcp};

/// A server that counts.
async fn counting(options: Options) -> TestServer {
    TestServer::with(Options { limits: true, ..options }).await
}

/// Calls until it is refused: how often it was not. A slow machine gets a few more, because 20 a second come back meanwhile.
async fn calls(client: &Client, op: &str, input: Value) -> usize {
    let client = client.clone().keeping();
    for i in 0..2000 {
        let res = client.raw(client.request(axum::http::Method::POST, &client.path(op)).json(&input)).await;
        if res.status() == 429 {
            let body: Value = res.json().await.unwrap();
            assert_eq!(body["error"]["message"], "Too many tries. Wait 1 second and try again.");
            assert_eq!(body["error"]["retry_after"], 1);
            return i;
        }
    }
    panic!("{op} is never refused");
}

#[tokio::test]
async fn every_other_operation_counts_per_session_or_token() {
    let s = counting(Options::default()).await;
    let bea = s.member("bea").await;
    let (other, token) = (bea.with_session().await, bea.with_token().await);
    assert!((300..1000).contains(&calls(&bea, "client.boot", nothing()).await));
    // One bucket for all operations: a second one would have 300 more.
    assert!(calls(&bea, "server.info", nothing()).await < 200);

    // Nor for another workspace: it is the session that counts.
    assert!(calls(&bea.at("nowhere"), "client.boot", nothing()).await < 200);

    // The same person's other browser and token, somebody else, and nobody are not held up.
    other.call("client.boot", nothing()).await;
    s.nobody().call("server.info", nothing()).await;
    // A token has one bucket for HTTP and MCP, too.
    let mcp = mcp::connect(&token).await;
    assert!((300..1000).contains(&calls(&token, "client.boot", nothing()).await));
    let mut heard = 0;
    loop {
        let answer = mcp.call_tool(rmcp::model::CallToolRequestParams::new("server_info")).await.unwrap();
        if answer.structured_content.unwrap()["error"]["code"] == "rate_limited" {
            break;
        }
        heard += 1;
        assert!(heard < 200, "MCP has a bucket of its own");
    }

    // Nobody counts per address, and a wrong setup link apart from the rest.
    assert!((299..1000).contains(&calls(&s.nobody(), "server.info", nothing()).await));
    assert!((120..200).contains(&calls(&s.nobody(), "setup.start", sample("setup.start")).await));
}

/// What somebody writes, per person: from every browser, with a token and over MCP.
#[tokio::test]
async fn messages_have_a_bucket_per_person() {
    let s = counting(Options::default()).await;
    let (bea, cem) = (s.member("bea").await, s.member("cem").await);
    let (other, token) = (bea.with_session().await, bea.with_token().await);
    let hello = json!({"channel": "general", "text": "Hello"});
    assert!((30..60).contains(&calls(&bea, "message.send", hello.clone()).await), "one comes back each second");
    for client in [&other, &token] {
        assert!(calls(client, "message.send", hello.clone()).await < 5, "a bucket of its own");
    }
    let mcp = mcp::connect(&token).await;
    let send =
        rmcp::model::CallToolRequestParams::new("message_send").with_arguments(hello.as_object().cloned().unwrap());
    let mut answer = mcp.call_tool(send.clone()).await.unwrap();
    for _ in 0..5 {
        answer = mcp.call_tool(send.clone()).await.unwrap();
    }
    assert_eq!(answer.structured_content.unwrap()["error"]["code"], "rate_limited");

    // She can still read, and others can write.
    bea.call("message.list", json!({"channel": "general"})).await;
    cem.call("message.send", hello).await;
}

/// And what somebody uploads, per person too.
#[tokio::test]
async fn uploads_have_a_bucket_per_person() {
    let s = counting(Options::default()).await;
    let (bea, cem) = (s.member("bea").await, s.member("cem").await);
    let uploads = async |client: &Client| {
        let client = client.clone().keeping();
        let request = || client.request(axum::http::Method::POST, "/test/api/v1/files?name=a").body("hi");
        for i in 0..200 {
            let res = client.raw(request()).await;
            if res.status() == 429 {
                assert_eq!(res.headers()["retry-after"], "1");
                return i;
            }
        }
        panic!("never refused");
    };
    assert!((60..120).contains(&uploads(&bea).await), "one comes back each second");
    assert!(uploads(&bea.with_token().await).await < 5, "a bucket of its own");
    // A file in a call is one of them too. On a slow machine one came back meanwhile.
    assert!(calls(&bea, "file.upload", json!({"name": "a", "content": "aGk="})).await < 5, "a bucket of its own");
    cem.upload("a", "text/plain", b"hi").await;
    // She can still write, and look at what is there.
    bea.call("message.send", json!({"channel": "general", "text": "Hello", "file_ids": [1]})).await;
    bea.call("file.show", json!({"file_id": 1})).await;
}

/// And what somebody searches, because that takes the server longest.
#[tokio::test]
async fn searches_have_a_bucket_per_person() {
    let s = counting(Options::default()).await;
    let (bea, cem) = (s.member("bea").await, s.member("cem").await);
    let hello = json!({"query": "hello"});
    assert!((20..60).contains(&calls(&bea, "message.search", hello.clone()).await), "two come back each second");
    assert!(calls(&bea.with_token().await, "message.search", hello.clone()).await < 10, "a bucket of its own");
    cem.call("message.search", hello).await;
    // She can still read and write.
    bea.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
}

/// Whoever has the address of an incoming webhook can fill one channel only so fast, from wherever they post.
#[tokio::test]
async fn an_incoming_webhook_has_a_bucket() {
    let s = counting(Options::default()).await;
    let (one, _) = hooks::incoming(&s.owner(), json!("general")).await;
    let (two, _) = hooks::incoming(&s.owner(), json!("general")).await;
    let post = async |path: &str| hooks::post(&s, path, r#"{"text": "hi"}"#).await;
    let mut taken = 0;
    let e = loop {
        match post(&one).await {
            Ok(_) => taken += 1,
            Err(e) => break e,
        }
    };
    assert!((30..60).contains(&taken), "{taken}");
    assert_eq!((e.status, e.code.as_str(), e.retry_after), (429, "rate_limited", Some(1)));
    post(&two).await.unwrap();
    // Nor does it hold up whoever made it.
    s.owner().call("message.send", json!({"channel": "general", "text": "Hello"})).await;
}

/// All that ask for the secret of a link, per address: whoever guesses gets nowhere, signed in or not.
#[tokio::test]
async fn the_links_have_one_bucket() {
    let s = counting(Options::default()).await;
    let (bea, token) = (s.member("bea").await, s.owner().invite(json!({})).await);
    let at = |address: &str| s.nobody().with("x-forwarded-for", address);
    let guesser = at("203.0.113.9");
    assert!((120..200).contains(&calls(&guesser, "invite.show", sample("invite.show")).await));
    for op in [
        "invite.show",
        "invite.start",
        "invite.finish",
        "setup.start",
        "setup.finish",
        "auth.start",
        "auth.finish",
        "auth.use_link",
        "auth.use_provider",
        "invite.use_provider",
    ] {
        assert!(calls(&guesser, op, sample(op)).await < 20, "{op} has a bucket of its own");
    }
    let same = bea.with("x-forwarded-for", "203.0.113.9");
    for op in ["invite.show", "invite.join", "passkey.start", "passkey.finish", "provider.start", "provider.again"] {
        assert!(calls(&same, op, sample(op)).await < 20, "signing in helps with {op}");
    }
    // Nothing else is held up, and nobody elsewhere.
    same.call("client.boot", nothing()).await;
    at("198.51.100.1").call("invite.show", s.link(&token)).await;
}

/// testing.md, section 9.5: two hundred links that nobody made.
#[tokio::test]
async fn whoever_guesses_links_waits_and_nobody_else() {
    let from = Some("192.168.1.20".parse().unwrap());
    let s = counting(Options { from, ..Default::default() }).await;
    // Without a `MOOT_URL` there is no proxy, so another `X-Forwarded-For` on each try does not help.
    let mut looked_at = 0;
    for i in 0..200 {
        let guesser = s.nobody().with("x-forwarded-for", &format!("203.0.113.{i}"));
        let e = guesser.fails("auth.use_link", sample("auth.use_link")).await;
        assert!([404, 429].contains(&e.status), "{e:?}");
        looked_at += u32::from(e.status == 404);
    }
    assert!((120..180).contains(&looked_at), "{looked_at}");

    // With a proxy it is each address on its own, and the right person gets in.
    let url = Some("https://chat.example.com".to_string());
    let s = counting(Options { from, url, ..Default::default() }).await;
    let at = |address: &str| s.nobody().with("host", "chat.example.com").with("x-forwarded-for", address);
    let bea = json!({"token": s.sign_in_token(&s.member("bea").await).await});
    assert!((120..200).contains(&calls(&at("203.0.113.9"), "auth.use_link", sample("auth.use_link")).await));
    assert_eq!(at("203.0.113.9").fails("auth.use_link", bea.clone()).await.status, 429);
    at("198.51.100.1").sign_in("auth.use_link", bea).await;
}

/// The order of contract.md, section 1: who is not signed in hears that, however often they ask.
#[tokio::test]
async fn who_is_not_signed_in_hears_that_first() {
    let s = counting(Options::default()).await;
    let nobody = s.nobody().keeping();
    for _ in 0..310 {
        assert_eq!(nobody.fails("client.boot", nothing()).await.status, 401);
    }
    s.nobody().call("server.info", nothing()).await;
}

/// Fills #general with this many messages of this person: nobody can write that many so fast.
async fn messages(s: &TestServer, by: &Client, count: usize) -> Vec<i64> {
    let by = by.id;
    let add = s.app.store.write(move |tx, _| {
        let sql = format!("INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (1, {by}, 'old', 0);");
        Ok(tx.execute_batch(&sql.repeat(count))?)
    });
    add.await.unwrap();
    let all = s.ask("SELECT json_group_array(id) FROM (SELECT id FROM messages WHERE text = 'old' ORDER BY id)").await;
    let all: Vec<i64> = serde_json::from_value(all).unwrap();
    all[all.len() - count..].to_vec()
}

/// It has to wait for the slow bucket: one comes back in 10 seconds, or in 60.
async fn waits(client: &Client, op: &str, input: Value, most: u64) {
    let e = client.fails(op, input).await;
    assert_eq!((e.status, e.code.as_str()), (429, "rate_limited"), "{op}: {}", e.message);
    assert!((2..=most).contains(&e.retry_after.unwrap()), "{op}: {:?}", e.retry_after);
}

/// Each is a folder, also for 14 days after it was deleted: ten at once, and then one a minute for each server admin.
#[tokio::test]
async fn making_workspaces_has_a_bucket_per_account() {
    let s = counting(Options::default()).await;
    let (olga, root) = (s.owner(), s.outside("root", true).await);
    // Refused ones count too. Two browsers are still one account.
    let taken = json!({"name": "Test", "address": "test"});
    for i in 0..10 {
        let client = if i % 2 == 0 { &olga } else { &olga.with_session().await };
        assert_eq!(client.fails("workspace.create", taken.clone()).await.status, 409);
    }
    let e = olga.fails("workspace.create", taken.clone()).await;
    assert_eq!((e.status, e.retry_after), (429, Some(60)));
    assert_eq!(root.fails("workspace.create", taken).await.status, 409);
    olga.call("workspace.list", nothing()).await;
}

/// A program that goes wrong, or a thief, does not empty a workspace.
#[tokio::test]
async fn what_destroys_has_a_bucket_for_each_key() {
    let s = counting(Options::default()).await;
    let bea = s.member("bea").await.keeping();
    let token = bea.with_token().await;
    let old = messages(&s, &bea, 80).await;
    let delete = |id: i64| json!({"message_id": id});
    // A question costs nothing.
    for _ in 0..40 {
        bea.asks("message.delete", delete(old[0])).await;
        token.asks("message.delete", delete(old[0])).await;
    }
    for id in &old[..30] {
        token.call("message.delete", delete(*id)).await;
    }
    waits(&token, "message.delete", delete(old[30]), 10).await;
    waits(&token, "message.edit", json!({"message_id": old[30], "text": "gone"}), 10).await;
    // What does not destroy goes on, and so does her browser: with that she ends the token.
    token.call("message.list", json!({"channel": "general"})).await;
    let id = bea.call("token.list", nothing()).await["items"][0]["id"].clone();
    // An edit counts too: nobody keeps the old text.
    for id in &old[30..59] {
        bea.call("message.edit", json!({"message_id": id, "text": "gone"})).await;
    }
    bea.call("token.revoke", json!({"token_id": id})).await;
    waits(&bea, "message.edit", json!({"message_id": old[60], "text": "gone"}), 10).await;
    waits(&bea, "message.delete", delete(old[60]), 10).await;
}

/// The same at the server: there is little to destroy, and a bucket for each key all the same.
#[tokio::test]
async fn what_destroys_has_a_bucket_at_the_server() {
    let s = counting(Options::default()).await;
    let bea = s.member("bea").await.keeping();
    let token = bea.with_server_token(May::Manage).await;
    let revoke = async |client: &Client| {
        bea.with_server_token(May::Read).await;
        let id = s.ask_server("SELECT json(max(id)) FROM tokens").await;
        client
            .raw(
                client
                    .request(axum::http::Method::POST, "/api/v1/account.revoke_token")
                    .json(&json!({"token_id": id, "sure": true})),
            )
            .await
    };
    for _ in 0..30 {
        assert_eq!(revoke(&token).await.status(), 200);
    }
    assert_eq!(revoke(&token).await.status(), 429);
    // What does not destroy goes on, and so does her browser.
    token.call("account.show", nothing()).await;
    assert_eq!(revoke(&bea).await.status(), 200);
}

/// Whoever puts a team in a private channel destroys nothing, and can go on writing. A program that does it can be a thief's.
#[tokio::test]
async fn a_team_fits_in_a_private_channel() {
    let s = counting(Options::default()).await;
    let bea = s.member("bea").await.keeping();
    let id = s.private("money", &[bea.id]).await;
    let add = "INSERT INTO users (handle, name, kind, role, created_at)
               WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 80)
               SELECT 'p' || i, 'P', 'bot', 'member', 0 FROM n";
    s.app.store.write(move |tx, _| Ok(tx.execute_batch(add)?)).await.unwrap();
    let into = |i: usize| json!({"channel": id, "user": format!("p{i}")});
    for i in 1..=40 {
        bea.call("channel.add_member", into(i)).await;
    }
    let sent = bea.call("message.send", json!({"channel": id, "text": "Welcome"})).await["id"].clone();
    bea.call("message.delete", json!({"message_id": sent})).await;

    let token = bea.with_token_that(May::Manage).await;
    for i in 41..=70 {
        token.call("channel.add_member", into(i)).await;
    }
    waits(&token, "channel.add_member", into(71), 10).await;
}

/// What makes something for everybody counts for each person, from all their browsers and tokens.
#[tokio::test]
async fn what_makes_something_has_a_bucket_for_each_person() {
    let s = counting(Options::default()).await;
    let (bea, cem) = (s.admin("bea").await.keeping(), s.member("cem").await);
    let (one, two) = (bea.with_token().await, bea.with_token().await);
    let there = bea.call("dm.open", json!({"users": ["cem"]})).await["id"].clone();
    for i in 0..27 {
        let client = if i % 2 == 0 { &one } else { &two };
        client.call("channel.create", json!({"name": format!("plans-{i}")})).await;
    }
    // What is refused made nothing.
    for _ in 0..5 {
        assert_eq!(one.fails("channel.create", json!({"name": "plans-1"})).await.status, 409);
    }
    bea.call("user.create_bot", json!({"handle": "robot", "name": "Robot"})).await;
    // A refused first message rolls back its DM. The last place is still there for the retry.
    let bad = json!({"channel": "@robot", "text": "hi", "file_ids": [123456]});
    assert_eq!(one.fails("message.send", bad).await.status, 404);
    one.call("message.send", json!({"channel": "@robot", "text": "hi", "nonce": "last"})).await;
    waits(&one, "channel.create", json!({"name": "one-more"}), 60).await;
    waits(&two, "channel.create", json!({"name": "one-more"}), 60).await;
    waits(&bea, "user.create_bot", json!({"handle": "robot-2", "name": "Robot"}), 60).await;
    waits(&bea, "dm.open", json!({"users": ["olga"]}), 60).await;
    // A bad first message still gets its own error even when making a DM would be refused.
    for (field, value, status) in
        [("nonce", json!("last"), 409), ("thread_id", json!(999), 404), ("file_ids", json!([999]), 404)]
    {
        let input = json!({"channel": "@olga", "text": "hi", (field): value});
        assert_eq!(bea.fails("message.send", input).await.status, status);
    }
    waits(&bea, "message.send", json!({"channel": "@olga", "text": "hi"}), 60).await;
    // One that is there costs nothing, and somebody else has their own.
    for _ in 0..3 {
        assert_eq!(two.call("dm.open", json!({"users": ["cem"]})).await["id"], there);
        bea.call("message.send", json!({"channel": "@cem", "text": "hi"})).await;
    }
    cem.call("channel.create", json!({"name": "one-more"})).await;
}
