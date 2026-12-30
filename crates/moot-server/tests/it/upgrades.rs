//! A folder from before 0.4.0: contract.md, section 2, "A folder from before 0.4.0", and one from before 0.7.0. What an upgrade of one database does is
//! tested beside it, in `store/mod.rs`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use moot_api::May;
use moot_server::log::Own;
use moot_server::{Server, Settings};
use serde_json::json;

use crate::numbers;
use crate::server::{Options, TestServer, nothing};
use crate::signing_in::come_in;

/// What 0.3.0 left behind.
fn old() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/v0.3.0.db")
}

/// Every file under a folder, by its path in there, with all that is in it.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                all.insert(path.strip_prefix(dir).unwrap().to_str().unwrap().into(), fs::read(&path).unwrap());
            }
        }
    }
    all
}

/// A folder of 0.3.0 that a crash left: with a `-wal`, the copy of an earlier upgrade, and an upload.
fn filled(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::copy(old(), dir.join("moot.db")).unwrap();
    fs::create_dir_all(dir.join("files/ab")).unwrap();
    for name in ["moot.db-wal", "moot.db-shm", "moot.db.v1", "moot.db.v2", "files/ab/photo"] {
        fs::write(dir.join(name), format!("this is {name}")).unwrap();
    }
    files(dir)
}

/// In the order in which they are moved: the database last.
const PARTS: [&str; 6] = ["files", "moot.db-shm", "moot.db-wal", "moot.db.v1", "moot.db.v2", "moot.db"];

async fn open(dir: &Path) -> Server {
    Server::open(dir, Settings::default()).await.unwrap()
}

#[tokio::test]
async fn before_0_4_0() {
    let dir = tempfile::tempdir().unwrap();
    let was = filled(dir.path());
    // Of somebody else, and of the server itself: they stay where they are.
    fs::write(dir.path().join("moot.lock"), "").unwrap();
    fs::write(dir.path().join("notes.txt"), "mine").unwrap();

    let aside = dir.path().join("before-0.4.0");
    let s = TestServer::on(dir, Options { empty: true, ..Default::default() }).await;
    assert_eq!(files(&aside), was);
    let here = |s: &TestServer| {
        let mut all: Vec<_> =
            fs::read_dir(s.dir()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.retain(|name| !name.contains(".db-"));
        all.sort();
        all
    };
    assert_eq!(here(&s), ["before-0.4.0", "moot.lock", "notes.txt", "nowhere.db", "server.db", "server.state"]);

    // It is a new server: one sets it up, and the old one's people are not in it.
    assert_eq!(s.nobody().call("server.info", nothing()).await["needs_setup"], true);
    let input = json!({
        "token": s.setup_token().await, "workspace_name": "Test", "workspace_address": "test", "handle": "olga",
        "name": "Olga",
    });
    let (_, olga) = come_in(&s.nobody(), "setup", input).await;
    olga.call("message.send", json!({"channel": "general", "text": "Hello"})).await;

    // A second start moves nothing.
    let s = s.restart().await;
    assert_eq!(files(&aside), was);
    assert_eq!(
        here(&s),
        ["before-0.4.0", "moot.lock", "notes.txt", "nowhere.db", "server.db", "server.state", "workspaces"]
    );

    // An older moot was started on the folder, and made a new one. That goes too, to a place of its own.
    fs::copy(old(), s.dir().join("moot.db")).unwrap();
    let s = s.restart().await;
    assert_eq!(files(&aside), was);
    let again = files(&s.dir().join("before-0.4.0-2"));
    assert_eq!(again.keys().collect::<Vec<_>>(), ["moot.db"]);
    assert!(again["moot.db"] == fs::read(old()).unwrap());
    assert_eq!(olga.call("message.list", json!({"channel": "general"})).await["items"][0]["text"], "Hello");
}

/// After each rename: what a crash there leaves is moved the rest of the way, into the same folder.
#[tokio::test]
async fn before_0_4_0_stopped_halfway() {
    for moved in 0..=PARTS.len() {
        let dir = tempfile::tempdir().unwrap();
        let was = filled(dir.path());
        let aside = dir.path().join("before-0.4.0");
        fs::create_dir(&aside).unwrap();
        for part in &PARTS[..moved] {
            fs::rename(dir.path().join(part), aside.join(part)).unwrap();
        }
        for _ in 0..2 {
            drop(open(dir.path()).await);
            assert_eq!(files(&aside), was, "after {moved}");
            assert!(!dir.path().join("before-0.4.0-2").exists());
        }
    }
}

/// An older moot ran on what was left, and made a new write-ahead log and new files. Nothing takes the place of what is there.
#[tokio::test]
async fn before_0_4_0_with_an_older_moot_in_between() {
    let dir = tempfile::tempdir().unwrap();
    let was = filled(dir.path());
    let aside = dir.path().join("before-0.4.0");
    fs::create_dir(&aside).unwrap();
    for part in &PARTS[..3] {
        fs::rename(dir.path().join(part), aside.join(part)).unwrap();
    }
    let first = files(&aside);
    fs::write(dir.path().join("moot.db-wal"), "a new one").unwrap();
    drop(open(dir.path()).await);

    assert_eq!(files(&aside), first);
    let second = files(&dir.path().join("before-0.4.0-2"));
    assert_eq!(second.keys().collect::<Vec<_>>(), ["moot.db", "moot.db-wal", "moot.db.v1", "moot.db.v2"]);
    assert_eq!(second["moot.db-wal"], b"a new one");
    assert!(second["moot.db"] == was["moot.db"]);
}

/// A failed copy and a crash leave the two databases apart. Only the first start has anything to put right.
#[tokio::test]
async fn the_start_reports_each_repair_once() {
    let s = numbers::server().await;
    // A workspace number of its own: all tests here share one log.
    let skip = "UPDATE sqlite_sequence SET seq = 27180 WHERE name = 'workspaces'";
    s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(skip)?)).await.unwrap();
    let dock = s.workspace("dock").await;
    let id = dock.app.id;
    let owner = dock.owner().account;
    let stuck =
        "CREATE TRIGGER stuck BEFORE UPDATE OF name ON workspaces BEGIN SELECT raise(ABORT, 'private-marker'); END";
    s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(stuck)?)).await.unwrap();
    dock.owner().call("workspace.update", json!({"name": "private-marker"})).await;
    let lines = numbers::lines(|line| line["event"] == "db.not_copied" && line["workspace"] == id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["what"], "workspace_name");
    assert!(lines[0]["cause"].is_string() && !lines[0].to_string().contains("private-marker"));

    let apart = "DROP TRIGGER stuck;
                 UPDATE workspaces SET ready = 0 WHERE address = 'dock';
                 UPDATE memberships SET account_id = 1 WHERE workspace_id = 27181;
                 INSERT INTO workspaces (address, name, created_at) VALUES ('unfinished', 'private-marker', 0)";
    s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(apart)?)).await.unwrap();
    let old = "UPDATE users SET handle = 'private-marker'; UPDATE workspace SET address = 'private-marker'";
    dock.app.store.write(move |tx, _| Ok(tx.execute_batch(old)?)).await.unwrap();
    drop(dock);
    let s = s.restart().await.restart().await;
    let lines = numbers::lines(|line| {
        line["event"] == "server.repaired" && (line["workspace"] == id || line["workspace"] == id + 1)
    })
    .await;
    let repairs: Vec<_> = lines
        .iter()
        .map(|line| {
            assert!(!line.to_string().contains("private-marker"));
            json!([line["workspace"], line["what"], line["account"]])
        })
        .collect();
    assert_eq!(
        json!(repairs),
        json!([
            [id, "workspace_ready", null],
            [id + 1, "workspace_removed", null],
            [id, "workspace_place", null],
            [id, "handle", owner],
            [id, "is_in", owner],
            [id, "is_out", 1],
            [id, "workspace_name", null]
        ])
    );
    let now = "SELECT json_array(w.name, m.account_id) FROM workspaces w JOIN memberships m ON m.workspace_id = w.id
               WHERE w.address = 'dock'";
    assert_eq!(s.ask_server(now).await, json!(["private-marker", owner]));
}

/// Both databases of 0.4.0 have version 1. Each has one line when it is upgraded, with the copy to go back to.
#[tokio::test]
async fn each_upgraded_database_has_one_line() {
    numbers::listen();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/v0.4.0");
    let s = TestServer::with(Options { data: Some(data), ..Default::default() }).await.restart().await;
    let version = "SELECT json(user_version) FROM pragma_user_version";
    for (file, workspace, to) in [
        ("server.db.v1", None, s.ask_server(version).await),
        ("workspaces/1/moot.db.v1", Some(1), s.ask(version).await),
    ] {
        let copy = Own::folder(&s.dir().join(file)).to_string();
        let lines = numbers::lines(|line| line["event"] == "server.upgraded" && line["copy"] == copy).await;
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line = &lines[0];
        assert_eq!((&line["workspace"], &line["from"], &line["to"]), (&json!(workspace), &json!(1), &to));
        assert!(line["ms"].is_number());
    }
}

/// The names of what is in an event changed then, and a workspace did not say where it is: contract.md, section 5.
#[tokio::test]
async fn before_0_7_0() {
    // One as 0.6.0 left it: today's, without what came since.
    let s = TestServer::start().await;
    s.member("ada").await.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
    let back = "DROP TABLE bot_renames; DROP INDEX files_loose_user; DROP INDEX users_avatar;
                DROP TABLE upload_namespace; DROP TABLE upload_objects; DROP TABLE actions; ALTER TABLE workspace DROP COLUMN server_id; ALTER TABLE workspace DROP COLUMN address;
                ALTER TABLE webhooks DROP COLUMN missed;
                ALTER TABLE tokens DROP COLUMN may; ALTER TABLE tokens DROP COLUMN manage_until;
                ALTER TABLE push_subscriptions DROP COLUMN off;
                INSERT INTO events (at, type, payload) VALUES (0, 'workspace.updated', '{\"workspace\":{\"general_id\":1}}');
                PRAGMA user_version = 4;";
    s.owner().with_token_that(May::Manage).await;
    s.app.store.write(|tx, _| Ok(tx.execute_batch(back)?)).await.unwrap();
    let mut folders = vec![s.stop().await];

    // And what each version before it left.
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    for version in ["v0.4.0", "v0.5.0", "v0.6.0"].map(|name| data.join(name)).iter().filter(|path| path.exists()) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("workspaces/1")).unwrap();
        for (from, to) in [("server.db", "server.db"), ("workspace.db", "workspaces/1/moot.db")] {
            fs::copy(version.join(from), dir.path().join(to)).unwrap();
        }
        folders.push(dir);
    }

    for dir in folders {
        let s = TestServer::on(dir, Options::default()).await;
        let olga = s.user(1).await;
        let boot = olga.call("client.boot", nothing()).await;
        assert_eq!((&boot["workspace"]["id"], &boot["workspace"]["address"]), (&json!(1), &json!("test")));
        let seq = boot["seq"].as_i64().unwrap();
        assert!(seq > 1_000_000, "the events did not start over: {seq}");

        // A token from before may write.
        let mays = s.ask("SELECT json_group_array(DISTINCT may) FROM tokens").await;
        assert_eq!(mays, json!(["write"]));
        assert_eq!(s.ask("SELECT json(count(manage_until)) FROM tokens").await, 0);

        // Whoever was away starts afresh, wherever they were.
        for since in [0, 1, 2] {
            assert_eq!(olga.call("event.list", json!({"since": since})).await["reset"], true);
            assert_eq!(olga.events_since(since).await.next("reset").await["data"], json!({}));
        }
        let left =
            "SELECT json_group_array(json_array(type, json(payload))) FROM events WHERE type = 'workspace.updated'";
        assert_eq!(s.ask(left).await, json!([["workspace.updated", {"workspace": boot["workspace"]}]]));

        // A second start changes nothing.
        let events = "SELECT json_group_array(json_array(seq, at, type, json(payload))) FROM events";
        let first = s.ask(events).await;
        let s = s.restart().await;
        assert_eq!(s.ask(events).await, first);
        assert_eq!(s.user(1).await.call("event.list", json!({"since": seq})).await["reset"], false);
    }
}

/// A workspace is deleted, and moot is upgraded before somebody restores it: its database is brought to the new version then.
#[tokio::test]
async fn a_deleted_workspace_from_before() {
    let s = TestServer::start().await;
    let dock = s.workspace("dock").await;
    let ada = dock.member("ada").await;
    ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
    // As the version before left it: today's, without its newest migration.
    let back = "DROP TABLE bot_renames; DROP INDEX files_loose_user; DROP INDEX users_avatar;
                DROP TABLE upload_namespace; DROP TABLE upload_objects; DROP TABLE actions; ALTER TABLE push_subscriptions DROP COLUMN off; PRAGMA user_version = 7;";
    let version = "SELECT json(user_version) FROM pragma_user_version";
    let newest = dock.ask(version).await;
    dock.app.store.write(|tx, _| Ok(tx.execute_batch(back)?)).await.unwrap();
    drop(dock);
    let (olga, input) = (s.owner(), json!({"address": "dock"}));
    olga.call("workspace.delete", input.clone()).await;

    let s = s.restart().await;
    // The start leaves it alone.
    let file = s.dir().join("workspaces/2/moot.db");
    let old = fs::read(&file).unwrap();
    assert!(!s.dir().join("workspaces/2/moot.db-wal").exists());
    olga.call("workspace.restore", input).await;
    assert_eq!(ada.call("message.list", json!({"channel": "general"})).await["items"][0]["text"], "Hello");
    let store = s.server.at("dock").store;
    let now = store.read(move |tx| Ok(tx.query_row(version, [], |r| r.get::<_, String>(0))?));
    assert_eq!(json!(now.await.unwrap().parse::<i64>().unwrap()), newest);
    // And there is a copy from before, as at a start.
    let copies =
        fs::read_dir(s.dir().join("workspaces/2")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    let copies: Vec<_> = copies.filter(|name| name.starts_with("moot.db.v")).collect();
    assert_eq!((copies, old.is_empty()), (vec!["moot.db.v7".to_string()], false));
}
