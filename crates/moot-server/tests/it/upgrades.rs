//! A folder from before 0.4.0: contract.md, section 2, "A folder from before 0.4.0". What an upgrade of one database does is
//! tested beside it, in `store/mod.rs`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use moot_server::{Server, Settings};
use serde_json::json;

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
    assert_eq!(here(&s), ["before-0.4.0", "moot.lock", "notes.txt", "nowhere.db", "server.db"]);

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
    assert_eq!(here(&s), ["before-0.4.0", "moot.lock", "notes.txt", "nowhere.db", "server.db", "workspaces"]);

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
