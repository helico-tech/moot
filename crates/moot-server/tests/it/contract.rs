//! The product stays on its rails.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Method, Request};
use axum::response::Response;
use moot_api::{Kind, OPS, Op, Who};
use moot_server::store::Store;
use moot_server::{Clock, VERSION, http};
use moot_web::{Asset, answer};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::samples::sample;
use crate::server::{Options, TestServer};
use crate::{events, mcp};

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A page of `docs/`.
pub fn doc(name: &str) -> String {
    fs::read_to_string(crates().parent().unwrap().join("docs").join(name)).unwrap()
}

/// The rows of the table under a heading of `docs/architecture.md`, each cell without the space around it.
fn spine(heading: &str) -> Vec<Vec<String>> {
    let page = doc("architecture.md");
    let section = page.split(&format!("\n## {heading}\n")).nth(1).and_then(|s| s.split("\n## ").next()).unwrap();
    let rows = section.lines().filter(|line| line.starts_with('|')).skip(2);
    rows.map(|row| row.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()).collect()
}

/// What stands between backticks.
fn code(cell: &str) -> impl Iterator<Item = &str> {
    cell.split('`').skip(1).step_by(2)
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

/// 2026-01-01: where the clock stands for the databases of `tests/data/`. With today's, their events would be too old to keep.
const THEN: i64 = 1_767_225_600_000;

/// `tests/data/` has what each released version left behind, `v0.1.0.db` and up: `UPDATE_DB=1` writes this version's.
#[tokio::test]
async fn old_databases_open() {
    let on = |db| Options { now: Some(THEN), db, ..Default::default() };

    let s = TestServer::with(on(None)).await;
    let ada = s.member("ada").await;
    ada.invite(json!({})).await;
    ada.call("message.send", sample("message.send")).await;
    s.bot("bot").await;
    events::tell(&s, "Test").await;
    drop(ada); // she holds the store open
    let dir = s.stop().await;
    let this = dir.path().join("moot.db");
    assert!(!dir.path().join("moot.db-wal").exists(), "the newest writes are not in moot.db yet");

    let data = crates().join("moot-server/tests/data");
    if std::env::var_os("UPDATE_DB").is_some() {
        fs::create_dir_all(&data).unwrap();
        fs::copy(&this, data.join(format!("v{VERSION}.db"))).unwrap();
    }
    // The first release makes the folder.
    let old = fs::read_dir(&data).into_iter().flatten().map(|entry| entry.unwrap().path());
    for db in old.filter(|path| path.extension().is_some_and(|e| e == "db")).chain([this]) {
        println!("{}", db.display()); // shown when it fails
        let s = TestServer::with(on(Some(db))).await;
        let owner = s.user(1).await;
        for op in OPS.iter().filter(|op| op.kind == Kind::Query) {
            let mut input = sample(op.id);
            // Only the right one gets an answer.
            if op.id == "invite.show" {
                input["token"] = json!(owner.with_session().await.invite(json!({})).await);
            }
            // An old one may have no message.
            if op.id == "message.show" {
                input["message_id"] = owner.call("message.send", sample("message.send")).await["id"].clone();
            }
            owner.call(op.id, input).await;
        }
        let heard = owner.events_since(0).await.until(|e| e["type"] == "ping").await;
        assert_eq!(heard[0]["seq"], 1, "its events are gone");
    }
}

/// The fixed list of the spine has these, and a later story builds them. A route that exists goes out of this list.
const ROUTES_TO_COME: [&str; 3] = ["/api/v1/files", "/files/{id}/{name}", "/hooks/{token}"];

#[tokio::test]
async fn routes_are_the_table_plus_the_list() {
    // axum has no list of its routes, but its `Debug` output has every path in quotes.
    let s = TestServer::start().await;
    let router = format!("{:?}", http::router(s.app.clone()));
    let ours = router.split("fallback_router").next().unwrap();
    let ours: BTreeSet<_> = ours.split('"').skip(1).step_by(2).filter(|text| text.starts_with('/')).collect();

    let rows = spine("Routes outside the table");
    let listed = rows.iter().flat_map(|row| code(&row[0])).map(|route| route.split(' ').next_back().unwrap());
    let mut list: BTreeSet<_> = listed.map(|path| if path == "/api/*" { "/api/{*rest}" } else { path }).collect();
    for path in ROUTES_TO_COME {
        assert!(list.remove(path), "docs/architecture.md does not list {path} any more");
    }
    list.extend(["/api/v1/{op}", "/api/"]);
    assert_eq!(ours, list, "a user-visible action is a row in the operation table, not a route of its own");
}

#[test]
fn only_http_makes_routes() {
    let mut all = Vec::new();
    files(&crates(), &mut all);
    let binary = crates().join("moot/src");
    let mut fallbacks = 0;
    for path in all.iter().filter(|path| path.extension().is_some_and(|e| e == "rs")) {
        // This file has the words in this test.
        if path.ends_with("tests/it/contract.rs") {
            continue;
        }
        let text = fs::read_to_string(path).unwrap();
        for word in [".route(", ".nest(", ".merge(", ".route_service("] {
            assert!(
                !text.contains(word) || path.ends_with("moot-server/src/http.rs"),
                "{} has `{word}`: a route belongs in moot-server/src/http.rs",
                path.display()
            );
        }
        let here = text.matches(".fallback(").count();
        assert!(here == 0 || path.starts_with(&binary), "{} has `.fallback(`", path.display());
        fallbacks += here;
    }
    assert!(fallbacks <= 1, "the web app is the one fallback, but crates/moot/src has {fallbacks}");
}

/// Those of `docs/design/contract.md`, "The web app's files": one for the app, one for a binary without it.
#[tokio::test]
async fn pages_have_the_policy() {
    let page = doc("design/contract.md");
    let policy = |before: &str| page.split(before).nth(1).unwrap().split('`').nth(1).unwrap();
    let (app, not_built) = (policy("| `Content-Security-Policy` |"), policy("says how to build it, under"));

    let s = TestServer::start().await;
    let router = http::router(s.app.clone()).fallback(moot_web::asset);
    let built =
        [Asset { path: "/index.html", kind: "text/html; charset=utf-8", gzip: false, bytes: b"<!doctype html>" }];
    for path in ["/", "/c/1", "/nothing/here"] {
        let has = |res: &Response| res.headers()["content-security-policy"].to_str().unwrap().to_string();
        assert_eq!(has(&answer(&built, &Method::GET, path)), app, "{path}");
        assert_eq!(has(&answer(&[], &Method::GET, path)), not_built, "{path}");
        // And the files that this build has.
        let request = Request::get(path).body(Body::empty()).unwrap();
        let res = router.clone().oneshot(request).await.unwrap();
        assert_eq!(has(&res), if moot_web::ASSETS.is_empty() { not_built } else { app }, "{path}");
    }
}

#[test]
fn every_operation_has_tests() {
    for op in OPS {
        let (noun, verb) = op.id.split_once('.').unwrap();
        let input = sample(op.id);
        assert!(input.is_object(), "samples.rs: the input of {} is an object", op.id);

        let file = format!("tests/it/ops/{noun}.rs");
        let tests = fs::read_to_string(crates().join("moot-server").join(&file));
        let tests = tests.unwrap_or_else(|_| panic!("{} has no tests: they go into {file}", op.id));
        let module =
            tests.split("\nmod ").map(|s| s.trim_start_matches("mod ")).find(|s| s.starts_with(&format!("{verb} {{")));
        let module = module.unwrap_or_else(|| panic!("{file} has no `mod {verb}` with the tests of {}", op.id));

        let has_fields =
            op.input_schema().get("properties").and_then(Value::as_object).is_some_and(|all| !all.is_empty());
        for (name, needed) in [("works", true), ("refused", op.who != Who::Anyone), ("bad_input", has_fields)] {
            assert!(!needed || module.contains(&format!("fn {name}(")), "{file}: `mod {verb}` needs a test `{name}`");
        }
    }
}

/// Until M6 the document may list more than the code.
#[test]
fn every_operation_is_in_the_spine() {
    let rows = spine("Operations (v1)");
    for op in OPS {
        let row = rows.iter().find(|row| code(&row[0]).next() == Some(op.id));
        let row = row.unwrap_or_else(|| panic!("docs/architecture.md does not list {}", op.id));
        let ours = (format!("{:?}", op.kind).to_lowercase(), if op.mcp { "yes" } else { "no" });
        assert_eq!(
            (row[1].clone(), row[4].as_str()),
            ours,
            "{}: its kind and MCP, in the document and in the code",
            op.id
        );
    }
}

#[tokio::test]
async fn mcp_tools_are_the_flagged_operations() {
    let s = TestServer::start().await;
    let mcp = mcp::connect(&s.bot("bot").await).await;
    let tool = |op: &Op| {
        let hints = json!({
            "readOnlyHint": op.kind == Kind::Query,
            "destructiveHint": op.kind == Kind::Destructive,
            "openWorldHint": true,
        });
        json!({"name": op.tool, "description": op.summary(), "inputSchema": op.input_schema(), "annotations": hints})
    };
    let ours: Vec<_> = OPS.iter().filter(|op| op.mcp).map(tool).collect();
    assert_eq!(json!(mcp.list_all_tools().await.unwrap()), json!(ours));
}

#[test]
fn openapi_is_current() {
    let file = crates().parent().unwrap().join("docs/openapi.json");
    if std::env::var_os("UPDATE_OPENAPI").is_some() {
        fs::write(&file, moot_api::openapi()).unwrap();
    }
    let old = fs::read_to_string(&file).unwrap_or_default();
    assert!(old == moot_api::openapi(), "docs/openapi.json is not that of the operation table: run just gen");
}
