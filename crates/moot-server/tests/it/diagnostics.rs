//! A change of levels, like the log itself, is for the whole process.

use std::process::Command;
use std::time::Duration;

use axum::http::Method;
use moot_api::May;
use moot_server::log::{self, Levels, Settings, event};
use serde_json::{Value, json};

use crate::server::{TestServer, nothing};

#[test]
fn changing_the_log_and_finding_problems() {
    let run = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "diagnostics::with_its_own_log", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && output.contains("1 passed"), "{output}{}", String::from_utf8_lossy(&run.stderr));
}

#[tokio::test]
#[ignore = "changing_the_log_and_finding_problems runs it without changing the log of the other servers"]
async fn with_its_own_log() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let settings = Settings { levels: Levels::read("error").unwrap(), slow: None, json: true };
    log::start_in_a_test(settings, Box::new(file.reopen().unwrap())).unwrap();
    let s = TestServer::start().await;
    expires_by_itself(&s).await;
    on_a_full_disk(&s, file.path()).await;
    a_thousand_failed_writes(&s).await;
}

async fn expires_by_itself(s: &TestServer) {
    let owner = s.owner();
    let program = owner.with_server_token(May::Manage).await;
    let check = async || owner.call("server.check", nothing()).await["log"].clone();
    let base = check().await;
    assert_eq!(base, json!({"log":"error", "slow":"off", "by_id":null, "expires_at":null}));
    let more = program.call("server.set_log", json!({"log":"http=debug", "slow":"10ms"})).await;
    assert_eq!(
        more,
        json!({"log":"error,http=debug", "slow":"10ms", "by_id":owner.account, "expires_at":s.clock().now().0 + 900_000})
    );
    assert_eq!(check().await, more);
    let action = &owner.call("server.list_actions", nothing()).await["items"][0];
    assert_eq!(action["op"], "server.set_log");
    assert_eq!(action["key"], "token");
    assert_eq!(action["on"], "server");
    assert_eq!(action["token_id"], 1);

    let slow = async || log::whole("message.search", "cli", tokio::time::sleep(Duration::from_millis(20))).await.1;
    let find = async |number| owner.call("server.list_problems", json!({"request":number})).await;
    let before = find(slow().await).await;
    assert_eq!(before["items"][0]["event"], "http.slow");
    s.clock().advance(Duration::from_millis(899_999));
    assert_eq!(check().await, more);
    s.clock().advance(Duration::from_millis(1));
    assert_eq!(check().await, base);
    assert_eq!(find(slow().await).await["count"], 0);
}

// An ordinary rollback changes nothing. A full disk is the one exception.
async fn on_a_full_disk(s: &TestServer, path: &std::path::Path) {
    let owner = s.owner();
    let check = async || owner.call("server.check", nothing()).await["log"].clone();
    let base = check().await;
    let sql = async |statement: &'static str| {
        s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(statement)?)).await.unwrap()
    };
    sql("CREATE TRIGGER stop AFTER INSERT ON actions BEGIN SELECT raise(ABORT, 'stop'); END").await;
    let input = json!({"log":"push=debug", "for":"2h"});
    assert_eq!(owner.fails("server.set_log", input.clone()).await.status, 500);
    assert_eq!(check().await, base);
    sql("DROP TRIGGER stop;
         CREATE TABLE too_big (a);
         CREATE TRIGGER stop AFTER INSERT ON actions BEGIN INSERT INTO too_big VALUES(zeroblob(100000)); END;
         PRAGMA max_page_count=1")
    .await;
    let on = owner.call("server.set_log", input).await;
    assert_eq!(on["log"], "error,push=debug");
    assert_eq!(on["expires_at"], s.clock().now().0 + 7_200_000);
    assert_eq!(check().await, on);
    assert_eq!(owner.call("server.list_actions", nothing()).await["count"], 1);
    assert_eq!(owner.call("server.set_log", nothing()).await, base);
    log::flush(Duration::from_secs(5));
    let lines = std::fs::read_to_string(path).unwrap();
    let changes: Vec<_> = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|line| line["event"] == "server.log_changed")
        .collect();
    assert_eq!(changes.len(), 3, "{changes:?}");
    assert!(changes[0].get("action").is_none());
    assert_eq!(changes[1]["action"], "missing");
    assert_eq!(changes[1]["account"], owner.account);
    assert_eq!(changes[2]["minutes"], 0);
    assert_eq!(changes[2]["action"], "missing");
}

// A warning stays visible even at error. One thousand failures cannot push the reason out.
async fn a_thousand_failed_writes(s: &TestServer) {
    let owner = s.owner();
    s.app
        .store
        .write(|tx, _| {
            tx.execute_batch(
                "CREATE TABLE too_big (a);
            CREATE TRIGGER stop BEFORE INSERT ON messages BEGIN INSERT INTO too_big VALUES(zeroblob(100000)); END;
            PRAGMA max_page_count=1",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let sender = owner.clone().keeping();
    let mut numbers = Vec::new();
    for _ in 0..1000 {
        let send = sender
            .request(Method::POST, "/test/api/v1/message.send")
            .json(&json!({"channel":"general", "text":"private words"}));
        let res = sender.raw(send).await;
        assert_eq!(res.status(), 503);
        numbers.push(res.json::<Value>().await.unwrap()["error"]["request"].clone());
    }
    let list = owner.call("server.list_problems", json!({"request": numbers[999]})).await;
    assert_eq!(list["count"], 1, "{list}");
    let one = &list["items"][0];
    assert_eq!(one["event"], "http.unavailable");
    assert_eq!(one["level"], "warn");
    assert_eq!(one["count"], 1000);
    assert_eq!(one["requests"], json!(&numbers[980..]));
    assert!(one["line"].as_str().unwrap().contains("op=message.send"));
    assert_eq!(owner.call("server.list_problems", json!({"request": numbers[979]})).await["count"], 0);
    let page = owner.call("server.list_problems", json!({"limit":1})).await;
    assert_eq!(page["items"][0], *one);
    assert_eq!(page["truncated"], true);
    event::server::setting { what: log::Own::folder(s.dir()) }.log();
    let rest = owner.call("server.list_problems", json!({"cursor":page["next_cursor"]})).await;
    assert!(rest["items"].as_array().unwrap().iter().any(|p| p["event"] == "server.disk_full"));
    assert!(rest["items"].as_array().unwrap().iter().all(|p| p["event"] != "server.setting" && p != one));
    let all = owner.call("server.list_problems", nothing()).await.to_string();
    assert!(!all.contains("private words") && !all.contains(s.dir().to_str().unwrap()), "{all}");
}
