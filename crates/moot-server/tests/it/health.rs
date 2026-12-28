//! What the host can share, and what nobody outside the server administration sees.
use std::time::Duration;

use axum::http::Method;
use serde_json::json;

use crate::server::{Options, TestServer, nothing};

#[tokio::test]
async fn only_the_host_sees_the_mark_or_the_numbers() {
    let s = TestServer::with(Options { url: Some("http://private.example".into()), ..Default::default() }).await;
    let (owner, admin) = (s.owner(), s.admin("privatename").await);
    let check = owner.call("server.check", nothing()).await;
    assert!(check["wrong"].as_array().unwrap().iter().any(|wrong| wrong["what"] == "no_https"));
    assert!(check["report"].as_str().unwrap().contains("no_https"));
    assert!(!check.to_string().contains("private"));
    assert_eq!(owner.call("account.show", nothing()).await["server_wrong"], true);
    assert!(admin.call("account.show", nothing()).await.get("server_wrong").is_none());
    assert_eq!(admin.fails("server.check", nothing()).await.status, 403);
}

#[tokio::test]
async fn the_last_hour_of_each_workspace() {
    let s = TestServer::start().await;
    let owner = s.owner();
    let second = s.workspace("elsewhere").await;
    s.clock().advance(Duration::from_secs(3600));
    second.owner().call("message.send", json!({"channel":"general", "text":"private text"})).await;
    let check = owner.call("server.check", nothing()).await;
    let rows = check["workspaces"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert!(row["database"].as_u64().unwrap() > 0);
        if row["id"] == second.app.id {
            assert_eq!(row["slowest_op"], "message.send");
        } else {
            assert!(row["slowest_op"].is_null());
        }
    }
    assert!(!check.to_string().contains("elsewhere"));
    s.clock().advance(Duration::from_secs(3600));
    let check = owner.call("server.check", nothing()).await;
    assert!(check["workspaces"].as_array().unwrap().iter().all(|row| row["slowest_op"].is_null()));
}

#[tokio::test]
async fn a_full_disk_does_not_make_the_chat_unready() {
    let s = crate::numbers::server().await;
    let who = s.nobody();
    let get = async |path: &str| {
        let res = who.raw(who.request(Method::GET, path)).await;
        let number = res.headers()["x-request-id"].to_str().unwrap().to_string();
        let answer = (res.status().as_u16(), res.text().await.unwrap());
        let lines = crate::numbers::lines_of(&number).await;
        assert!(!lines.iter().any(|line| line["event"] == "http.failed"), "{lines:?}");
        answer
    };
    for (limit, expected) in
        [("PRAGMA max_page_count=1", (503, "not well")), ("PRAGMA max_page_count=1000000", (200, "ok"))]
    {
        s.app.store.write(move |tx, _| Ok(tx.execute_batch(limit)?)).await.unwrap();
        s.server.check_health().await;
        for _ in 0..3 {
            assert_eq!(get("/healthz/full").await, (expected.0, expected.1.into()));
        }
        assert_eq!(get("/healthz").await, (200, "ok".into()));
    }
}
