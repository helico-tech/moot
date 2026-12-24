//! The product stays on its rails.

use std::fs;
use std::path::{Path, PathBuf};

use moot_server::Clock;
use moot_server::store::Store;

use crate::server::TestServer;

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Every file of the crates that is ours.
fn files(dir: &Path, all: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            all.push(path);
        } else if !path.ends_with("node_modules") && !path.ends_with("ui") {
            files(&path, all);
        }
    }
}

#[test]
fn only_store_names_rusqlite() {
    let mut all = Vec::new();
    files(&crates(), &mut all);
    let store = crates().join("moot-server/src/store");
    let manifest = crates().join("moot-server/Cargo.toml");
    let named = |path: &PathBuf| {
        let looked_at = path.extension().is_some_and(|e| e == "rs" || e == "toml");
        // This file has the word in the name of the test.
        let allowed = path.starts_with(&store) || *path == manifest || path.ends_with("tests/it/contract.rs");
        looked_at && !allowed && fs::read_to_string(path).unwrap().contains("rusqlite")
    };
    assert!(all.iter().any(|path| path.starts_with(&store)), "the store is not where this test looks for it");
    let wrong: Vec<_> = all.iter().filter(|path| named(path)).collect();
    assert!(wrong.is_empty(), "SQL belongs in moot-server/src/store, but these name rusqlite: {wrong:?}");
}

#[tokio::test]
async fn every_migration_file_is_in_the_list() {
    let s = TestServer::start().await;
    let version = s.app.store.read(|tx| Ok(tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?)).await;
    let files = fs::read_dir(crates().join("moot-server/migrations")).unwrap().count();
    assert_eq!(version.unwrap(), files as i64, "a new file in migrations/ also goes into MIGRATIONS in store/mod.rs");
}

#[tokio::test]
async fn a_newer_database_is_refused() {
    let s = TestServer::start().await;
    let known = fs::read_dir(crates().join("moot-server/migrations")).unwrap().count();
    let newer = format!("PRAGMA user_version = {}", known + 1);
    s.app.store.write(move |tx, _| Ok(tx.execute_batch(&newer)?)).await.unwrap();

    // The server still runs, so the newest writes are in moot.db-wal: what a crash leaves behind.
    let dir = tempfile::tempdir().unwrap();
    for name in ["moot.db", "moot.db-wal"] {
        fs::copy(s.db().with_file_name(name), dir.path().join(name)).unwrap();
    }
    let read = || ["moot.db", "moot.db-wal"].map(|name| fs::read(dir.path().join(name)).unwrap());
    let before = read();
    assert!(!before[1].is_empty());

    let Err(e) = Store::open(&dir.path().join("moot.db"), Clock::default()) else { panic!("it was opened") };
    let text = format!(
        "This data is from a newer moot (database version {}, this moot knows {known}). \
         Install the newer version, or restore a backup.",
        known + 1
    );
    assert_eq!(e.to_string(), text);
    assert!(read() == before, "the file changed");
}
