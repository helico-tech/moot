//! A database from an older version: the copy that is made of it first, and the way back. docs/design/release.md, section 8,
//! "Upgrades".

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use moot_server::Clock;
use moot_server::store::Store;
use serde_json::{Value, json};

use crate::server::{Options, TestServer};

/// What 0.1.0 left behind: version 1, from before there were messages.
fn old() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/v0.1.0.db")
}

/// The `user_version` in the header of the file: nobody has to open it, which could change it.
fn version(db: &Path) -> u32 {
    u32::from_be_bytes(fs::read(db).unwrap()[60..64].try_into().unwrap())
}

async fn upgraded(db: PathBuf) -> TestServer {
    TestServer::with(Options { db: Some(db), ..Default::default() }).await
}

const TOLD: &str =
    "SELECT json_group_array(json_array(seq, type, json_extract(payload, '$.workspace.name'))) FROM events";
const PEOPLE: &str = "SELECT json_group_array(json_array(id, handle, name, password_hash)) FROM users";

#[tokio::test]
async fn an_older_database_is_copied_first_and_one_can_go_back_to_it() {
    let s = upgraded(old()).await;
    let copy = s.db().with_file_name("moot.db.v1");
    assert_eq!(version(&copy), 1);
    assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
    let owner = s.user(1).await;
    let boot = owner.call("client.boot", json!({})).await;
    let (people, newest) = (s.ask(PEOPLE).await, boot["seq"].as_i64().unwrap());
    owner.call("message.send", json!({"channel": "general", "text": "After the upgrade"})).await;
    let place = newest + 1;
    drop(owner); // she holds the store open

    // Going back: the copy is a whole database of the old version, with a place for events far above any that a tab knows.
    // The old program is not here, so it is this one that opens it, and upgrades it once more.
    let dir = s.stop().await;
    let files = || {
        let mut all: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        all.sort();
        all
    };
    assert_eq!(files(), ["moot.db", "moot.db.v1"], "something else is left");
    assert_eq!(version(&dir.path().join("moot.db")), fs::read_dir("migrations").unwrap().count() as u32);
    let s = upgraded(copy).await;
    assert_eq!(version(&s.db().with_file_name("moot.db.v1")), 1);
    assert_eq!(s.ask(PEOPLE).await, people);
    assert_eq!(s.ask(TOLD).await, json!([[newest + 1_000_000, "workspace.updated", boot["workspace"]["name"]]]));
    let owner = s.user(1).await;
    assert_eq!(owner.call("message.list", json!({"channel": "general"})).await["items"], json!([]));
    for since in [0, newest, place] {
        assert_eq!(owner.events_since(since).await.frame().await.unwrap()["type"], "reset", "since={since}");
    }
}

/// The copy is that of the last time, and what a crash left in the middle of one is no trouble.
#[tokio::test]
async fn an_earlier_copy_gives_way() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    fs::copy(old(), file("moot.db")).unwrap();
    for name in ["moot.db.v1", "moot.db.v1.part"] {
        fs::write(file(name), "from another time").unwrap();
    }
    drop(Store::open(&file("moot.db"), Clock::default()).unwrap());
    assert_eq!(version(&file("moot.db.v1")), 1);
    assert!(!file("moot.db.v1.part").exists());

    // Neither a new database nor one of this version is copied.
    fs::remove_file(file("moot.db.v1")).unwrap();
    drop(Store::open(&file("moot.db"), Clock::default()).unwrap());
    drop(Store::open(&file("new.db"), Clock::default()).unwrap());
    let made = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    assert_eq!(made.filter(|name| name.contains(".v")).count(), 0);
}

#[tokio::test]
async fn without_a_copy_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("moot.db");
    fs::copy(old(), &db).unwrap();
    let before = fs::read(&db).unwrap();
    // Nothing can take the place of a folder with something in it.
    fs::create_dir_all(dir.path().join("moot.db.v1/x")).unwrap();
    let Err(e) = Store::open(&db, Clock::default()) else { panic!("it was opened") };
    let start = "Cannot copy the database before the upgrade, so nothing was changed: ";
    assert!(e.to_string().starts_with(start), "{e}");
    assert!(fs::read(&db).unwrap() == before, "the file changed");
    assert!(!dir.path().join("moot.db.v1.part").exists());

    fs::remove_dir_all(dir.path().join("moot.db.v1")).unwrap();
    let store = Store::open(&db, Clock::default()).unwrap();
    let count = store.read(|tx| Ok(tx.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))?)).await;
    assert_eq!(json!(count.unwrap()), Value::from(0));
}
