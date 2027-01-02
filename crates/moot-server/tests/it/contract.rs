//! The product stays on its rails.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request};
use axum::response::Response;
use moot_api::{
    About, Again, ChannelKind, Close, Kind, Limit, May, OPS, Op, PROMISE, ROUTES, Right, STEPS, Scope, Who,
};
use moot_server::store::newest_seq;
use moot_server::{OURS, Server, Settings, VERSION, http};
use moot_web::{Asset, answer};
use rmcp::RoleClient;
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::samples::sample;
use crate::server::{Client, Options, TestServer};
use crate::{events, mcp, provider, stays};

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
    let section = page.split(&format!("# {heading}\n")).nth(1).and_then(|s| s.split("\n##").next()).unwrap();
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

/// ADR 0010: the table of settings names the variables, and beside it are only `MOOT_CONFIG` and those of the tests.
#[test]
fn only_the_table_reads_a_variable() {
    let mut all = Vec::new();
    files(&crates(), &mut all);
    let ours = |path: &&PathBuf| path.extension().is_some_and(|e| e == "rs") && path.iter().any(|part| part == "src");
    let mut looked_at = 0;
    for path in all.iter().filter(ours) {
        let text = fs::read_to_string(path).unwrap();
        for line in text.split("#[cfg(test)]\nmod ").next().unwrap().lines().filter(|line| line.contains("env::var")) {
            looked_at += 1;
            let is_a_test = line.contains("\"MOOT_TEST_");
            let is_of_us = line.contains("MOOT") || !line.contains('"');
            assert!(is_a_test || !is_of_us || path.ends_with("moot/src/config.rs"), "{}: {line}", path.display());
        }
    }
    assert!(looked_at > 3);
}

/// How many files the migrations of this kind have.
fn known(kind: &str) -> usize {
    fs::read_dir(crates().join("moot-server/migrations").join(kind)).unwrap().count()
}

#[tokio::test]
async fn every_migration_file_is_in_the_list() {
    let s = TestServer::start().await;
    for (store, kind) in [(&s.server.accounts, "server"), (&s.app.store, "workspace")] {
        let version = store.read(|tx| Ok(tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?)).await;
        let text = "a new file in migrations/ also goes into Kind::migrations in store/mod.rs";
        assert_eq!(version.unwrap(), known(kind) as i64, "{kind}: {text}");
    }
}

#[tokio::test]
async fn a_newer_database_is_refused() {
    for (kind, name) in [("server", "server.db"), ("workspace", "workspaces/1/moot.db")] {
        let s = TestServer::start().await;
        let known = known(kind);
        let store = if kind == "server" { &s.server.accounts } else { &s.app.store };
        let newer = format!("PRAGMA user_version = {}", known + 1);
        store.write(move |tx, _| Ok(tx.execute_batch(&newer)?)).await.unwrap();

        // The server still runs, so the newest writes are in the `-wal`: what a crash leaves behind.
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("workspaces/1")).unwrap();
        let files = ["server.db", "workspaces/1/moot.db"].map(|name| [name.to_string(), format!("{name}-wal")]);
        let files = files.concat();
        for name in &files {
            fs::copy(s.dir().join(name), dir.path().join(name)).unwrap();
        }
        let read = || files.iter().map(|name| fs::read(dir.path().join(name)).unwrap()).collect::<Vec<_>>();
        let before = read();
        assert!(files.iter().zip(&before).all(|(_, file)| !file.is_empty()));

        let Err(e) = Server::open(dir.path(), Settings::default()).await else { panic!("it was opened") };
        let text = format!(
            "This data is from a newer moot (database version {}, this moot knows {known}). \
             Install the newer version, or restore a backup.",
            known + 1
        );
        assert_eq!(e.to_string(), text);
        assert!(read() == before, "{name} is newer, and something changed");
    }
}

/// 2026-01-01: where the clock stands for the databases of `tests/data/`. With today's, their events would be too old to keep.
const THEN: i64 = 1_767_225_600_000;

/// `tests/data/` has what each released version left behind, from `v0.4.0/` on: `UPDATE_DB=1` writes this version's. The one file
/// `v0.3.0.db` is for `upgrades.rs`.
#[tokio::test]
async fn old_databases_open() {
    let on = |data| Options { now: Some(THEN), data, ..Default::default() };

    let s = TestServer::with(on(None)).await;
    let ada = s.member("ada").await;
    ada.invite(json!({})).await;
    ada.call("message.send", sample("message.send")).await;
    s.bot("bot").await;
    events::tell(&s, "Test").await;
    drop(ada);
    let dir = s.close().await;
    let this = dir.path().join("this");
    fs::create_dir(&this).unwrap();
    for (from, to) in [("server.db", "server.db"), ("workspaces/1/moot.db", "workspace.db")] {
        assert!(!dir.path().join(format!("{from}-wal")).exists(), "the newest writes are not in {from} yet");
        fs::copy(dir.path().join(from), this.join(to)).unwrap();
    }

    let data = crates().join("moot-server/tests/data");
    if std::env::var_os("UPDATE_DB").is_some() {
        let new = data.join(format!("v{VERSION}"));
        fs::create_dir_all(&new).unwrap();
        for name in ["server.db", "workspace.db"] {
            fs::copy(this.join(name), new.join(name)).unwrap();
        }
    }
    let old = fs::read_dir(&data).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_dir());
    for version in ["0.4.0", "0.5.0", "0.6.0", "0.7.0", "0.8.0", "0.9.0", "0.10.0", "0.10.1", "0.11.0"] {
        assert!(data.join(format!("v{version}")).is_dir(), "missing the folder from {version}");
    }
    for (data, this) in old.map(|data| (data, false)).chain([(this, true)]) {
        println!("{}", data.display()); // shown when it fails
        // The events of before 0.7.0 are not there any more: `upgrades.rs`. From then on they stay.
        let kept = this || !["v0.4.0", "v0.5.0", "v0.6.0"].iter().any(|old| data.ends_with(old));
        let s = TestServer::with(on(Some(data))).await;
        let token = s.user(1).await;
        let boot = token.call("client.boot", json!({})).await;
        assert_eq!(boot["workspace"]["name"], "Test");
        let people: BTreeSet<_> =
            boot["users"].as_array().unwrap().iter().map(|user| user["handle"].as_str().unwrap()).collect();
        assert_eq!(people, BTreeSet::from(["ada", "bot", "olga"]));
        let messages = token.call("message.list", json!({"channel": "general"})).await;
        assert_eq!(messages["count"], 1);
        assert_eq!(messages["items"][0]["text"], "Hello");
        // The first account is that of the first owner.
        let mut owner = token.clone();
        owner.account = 1;
        let owner = owner.with_session().await;
        for op in OPS.iter().filter(|op| op.kind == Kind::Query) {
            let mut input = sample(op.id);
            // Only the right one gets an answer.
            if op.id == "invite.show" {
                input = s.link(&owner.invite(json!({})).await);
            }
            // An old one may have no message.
            if op.id == "message.show" {
                input["message_id"] = owner.call("message.send", sample("message.send")).await["id"].clone();
            }
            // Nor a file.
            if ["file.show", "file.download"].contains(&op.id) {
                input["file_id"] = json!(owner.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await);
            }
            owner.call(op.id, input).await;
        }
        let first = token.call("event.list", json!({"since": 0})).await;
        assert_eq!(first["reset"], !kept, "its events are there, or gone");
        let since = if kept { 0 } else { boot["seq"].as_i64().unwrap() - 1 };
        let mut heard = token.events_since(since).await.until(|e| e["type"] == "ping").await;
        // Only on the stream: contract.md, section 7.
        heard.retain(|event| event["type"] != "presence");
        assert_eq!(heard[0]["seq"], since + 1);
        let page = token.call("event.list", json!({"since": since, "limit": 500})).await;
        assert_eq!(page["items"].as_array().unwrap()[..], heard[..heard.len() - 1]);
    }
}

/// The fixed list of the spine has these, and a later story builds them. A route that exists goes out of this list.
const ROUTES_TO_COME: [&str; 0] = [];

/// Every route of the router. axum has no list of them, but its `Debug` output has every path in quotes.
fn routes(router: &str) -> BTreeSet<&str> {
    let ours = router.split("fallback_router").next().unwrap();
    ours.split('"').skip(1).step_by(2).filter(|text| text.starts_with('/')).collect()
}

#[tokio::test]
async fn routes_are_the_table_plus_the_list() {
    let s = TestServer::start().await;
    let router = format!("{:?}", http::router(s.server.clone()));
    let ours = routes(&router);

    let rows = spine("Routes outside the table");
    let listed = rows.iter().flat_map(|row| code(&row[0])).map(|route| route.split(' ').next_back().unwrap());
    let mut list: BTreeSet<_> = listed.map(|path| path.replace("/*", "/{*rest}")).collect();
    for path in ROUTES_TO_COME {
        assert!(list.remove(path), "docs/architecture.md does not list {path} any more");
    }
    list.extend(
        ["/api/v1/{op}", "/api/", "/files/", "/{workspace}/api/v1/{op}", "/{workspace}/api/"].map(String::from),
    );
    assert_eq!(
        ours,
        list.iter().map(String::as_str).collect(),
        "a user-visible action is a row in the operation table, not a route of its own"
    );
}

/// These of the router are in no document: the login provider sends a browser there, and the rest says 404.
const NOT_FOR_PROGRAMS: [&str; 10] = [
    "/oidc/start",
    "/oidc/callback",
    "/api",
    "/api/",
    "/api/{*rest}",
    "/files",
    "/files/",
    "/files/{*rest}",
    "/{workspace}/api",
    "/{workspace}/api/",
];

/// The ways that are no operation: `ROUTES` against the router, what each answers, and the document.
#[tokio::test]
async fn the_routes_are_these() {
    let s = TestServer::start().await;
    let router = format!("{:?}", http::router(s.server.clone()));
    let mut ours = routes(&router);
    for path in
        NOT_FOR_PROGRAMS.into_iter().chain(["/{workspace}/api/{*rest}", "/api/v1/{op}", "/{workspace}/api/v1/{op}"])
    {
        assert!(ours.remove(path), "the router has no {path} any more");
    }
    assert_eq!(ours, ROUTES.iter().map(|route| route.path).collect(), "the router and `ROUTES`");
    assert_eq!(ours.len(), ROUTES.len(), "one of `ROUTES` is there twice");

    // What the log says of each. One that is not in there is a page in the log.
    ours.extend(["/oidc/start", "/oidc/callback", "/api/v1/{op}", "/{workspace}/api/v1/{op}"]);
    assert!(ours.remove("/{workspace}/hooks/{token}"), "a webhook has a name of its own");
    assert_eq!(ours, http::PATTERNS.into(), "the router and `PATTERNS`");

    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    let nobody = s.nobody();
    for route in ROUTES {
        let one = &document["paths"][route.path][route.method];
        assert_eq!(one["summary"], route.summary, "{}", route.path);
        // The client of the web app makes a call of each `operationId`.
        assert!(one.get("operationId").is_none(), "{} is no operation", route.path);

        let path = route.path.replace("{workspace}", "test").replace("{id}", "1").replace("{name}", "a.txt");
        let path = path.replace("{token}", "not-a-real-token");
        let ask = |method: Method| nobody.raw(nobody.request(method, &path));
        let method = Method::from_bytes(route.method.to_uppercase().as_bytes()).unwrap();
        assert_ne!(ask(method).await.status(), 405, "{} {}", route.method, route.path);
        // MCP answers a `GET` in its own way.
        if !path.ends_with("/mcp") {
            let other = ask(if route.method == "get" { Method::POST } else { Method::GET }).await;
            assert!(
                matches!(other.status().as_u16(), 404 | 405),
                "{} takes another method too: {}",
                route.path,
                other.status()
            );
        }
    }
}

/// Why a stream ends: contract.md, section 5, "The stream", `Close`, and the document.
#[test]
fn the_close_codes_are_these() {
    let page = doc("design/contract.md");
    let table = page.split("| Close | Reason text | The client |\n").nth(1).unwrap();
    let mut listed = BTreeSet::new();
    for row in table.lines().skip(1).take_while(|line| line.starts_with('|')) {
        let cells: Vec<_> = row.trim_matches('|').split('|').map(str::trim).collect();
        if let Ok(number) = cells[0].parse::<u16>() {
            listed.extend(code(cells[1]).map(|reason| (number, reason)));
        }
    }
    assert_eq!(listed, Close::ALL.iter().map(|close| (close.code, close.reason)).collect());
    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    let shown = document["paths"]["/{workspace}/api/v1/events"]["get"]["x-close-codes"].as_array().unwrap();
    assert_eq!(shown.len(), Close::ALL.len());
}

/// contract.md, section 6: the table against `Limit`, and who is in which bucket.
#[test]
fn the_limits_are_these() {
    let page = doc("design/contract.md");
    let table = page.split("| What | Counted per | Size | Refill |\n").nth(1).unwrap();
    let rows: Vec<Vec<&str>> = (table.lines().skip(1).take_while(|line| line.starts_with('|')))
        .map(|row| row.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    assert_eq!(rows.len(), Limit::ALL.len());
    let mut left: Vec<_> = Limit::ALL.to_vec();
    for row in rows {
        let (many, each) = row[3].split_once(' ').unwrap();
        let each = match each {
            "a second" => 1000,
            "a minute" => 60_000,
            "every 10 seconds" => 10_000,
            other => panic!("how long is {other}?"),
        };
        let every = Duration::from_millis(each / many.parse::<u64>().unwrap());
        let mut names: BTreeSet<_> = code(row[0]).map(String::from).collect();
        // All of these have the numbers of the row, and one of them is the row.
        let is_same = |one: &Limit| one.per() == row[1] && one.size().to_string() == row[2] && one.every() == every;
        let at = left.iter().position(|one| {
            let ops = OPS.iter().filter(|op| op.limit() == *one || op.limit_on_top() == Some(*one));
            let mut ours: BTreeSet<_> = match one {
                // Too many to name.
                Limit::Others => BTreeSet::new(),
                Limit::Destroys => ops.filter(|op| !op.asks_for_sure()).map(|op| op.id.to_string()).collect(),
                _ => ops.map(|op| op.id.to_string()).collect(),
            };
            if *one == Limit::Destroys {
                names.remove("sure");
            }
            if *one != Limit::Others {
                ours.extend(STEPS.iter().filter(|step| step.limit() == *one).map(|step| step.id.to_string()));
            }
            let routes = ROUTES.iter().filter(|route| route.limit == Some(*one));
            ours.extend(routes.map(|route| format!("{} {}", route.method.to_uppercase(), route.path)));
            is_same(one) && ours == names
        });
        let at = at.unwrap_or_else(|| panic!("no `Limit` is this row of contract.md, section 6: {row:?}"));
        left.remove(at);
    }
}

/// The `curl` line of the document does what it says, and README and contract.md have the same words as the document.
#[tokio::test]
async fn the_document_says_how_to_begin() {
    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    let start = document["info"]["description"].as_str().unwrap();
    let line = start.lines().find(|line| line.starts_with("curl ")).unwrap();
    let readme = doc("../README.md");
    assert!(readme.contains(line), "README.md, \"From a program\", has another line than the document:\n{line}");
    let page = doc("design/contract.md").split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(page.contains(PROMISE) && start.contains(PROMISE), "contract.md, section 1, \"What stays\"");
    assert_eq!(document["info"]["license"]["identifier"], "MIT OR Apache-2.0");

    let s = TestServer::start().await;
    let bea = s.member("bea").await;
    let token = bea.with_token().await;
    let line = line.replace("https://chat.example.com/stroopwafel", &format!("http://{}/test", s.addr));
    let line = line.replace("$MOOT_TOKEN", token.token());
    let line = line.replacen("curl ", "curl -sS --noproxy '*' ", 1);
    let run = tokio::task::spawn_blocking(|| Command::new("sh").arg("-c").arg(line).output()).await.unwrap().unwrap();
    let said = String::from_utf8_lossy(&run.stdout).into_owned();
    let message: Value =
        serde_json::from_str(&said).unwrap_or_else(|_| panic!("{said}{}", String::from_utf8_lossy(&run.stderr)));
    assert_eq!((&message["text"], &message["user_id"]), (&json!("Hello"), &json!(bea.id)), "{message}");
}

/// The pages of the web app that are not a workspace's: ui.md, section 3.
const PAGES: [&str; 5] = ["setup", "login", "link", "server", "kit"];
/// Of these the web app has none yet. One that exists goes out of this list.
const PAGES_TO_COME: [&str; 0] = [];

/// contract.md, section 1: else a workspace would stand in the way of the server, or the other way round.
#[tokio::test]
async fn no_workspace_takes_our_address() {
    let s = TestServer::start().await;
    let router = format!("{:?}", http::router(s.server.clone()));
    let routes = routes(&router).into_iter().filter(|path| !path.starts_with("/{workspace}"));
    let parts = routes.chain(moot_web::ASSETS.iter().map(|asset| asset.path)).filter_map(|path| path.split('/').nth(1));
    // A workspace's address has no dot, so a file at the top never has one.
    let ours: BTreeSet<_> = parts.chain(PAGES).filter(|part| !part.is_empty() && !part.contains('.')).collect();
    for part in ours {
        assert!(OURS.contains(&part), "/{part} is ours: it goes into OURS in moot-server/src/text.rs");
    }

    // The pages of the web app are all in the list here, and the list in the document is that of the code.
    let app = fs::read_to_string(crates().join("moot-web/ui/src/app/routes.tsx")).unwrap();
    for page in PAGES {
        let has = app.contains(&format!("\"/{page}"));
        assert_eq!(has, !PAGES_TO_COME.contains(&page), "routes.tsx and the page /{page}");
    }
    let page = doc("design/contract.md");
    for name in OURS {
        assert!(page.contains(&format!("`{name}`")), "contract.md, section 1, does not name {name}");
    }
}

/// An operation is at one of the two places, and the other one says where.
#[tokio::test]
async fn every_operation_says_where() {
    let s = TestServer::start().await;
    let (olga, nobody) = (s.owner(), s.nobody());
    let steps = STEPS.iter().map(|step| (step.id, step.scope));
    for (id, scope) in OPS.iter().map(|op| (op.id, op.scope)).chain(steps) {
        let (wrong, right) = match scope {
            Scope::Server => (format!("/test/api/v1/{id}"), format!("the server: POST /api/v1/{id}.")),
            Scope::Workspace => (format!("/api/v1/{id}"), format!("a workspace: POST /<workspace>/api/v1/{id}.")),
        };
        // Whoever asks: it is about the address.
        for client in [&olga, &nobody] {
            let res = client.raw(client.request(Method::POST, &wrong).json(&sample(id))).await;
            assert_eq!(res.status(), 404, "{wrong}");
            let error = res.json::<Value>().await.unwrap()["error"].take();
            let expected = format!("{id} belongs to {right} This is moot {VERSION}.");
            assert_eq!((&error["code"], &error["message"]), (&json!("no_operation"), &json!(expected)));
        }
    }
}

/// Signing in as somebody without showing anything is for the made-up team, whatever a server is started with.
#[tokio::test]
async fn the_demo_is_only_the_demo() {
    // Everything that a flag or a variable can set. One more does not compile here before it is in the list below.
    let Settings {
        clock: _,
        asset: _,
        url: _,
        limits: _,
        times: _,
        any_push_service: _,
        names: _,
        from: _,
        max_upload: _,
        provider: _,
        config_file: _,
        sources: _,
        log_path: _,
        last_stop_unclean: _,
    } = Settings::default();
    let url = |url: &str| Some(url.to_string());
    for options in [
        Options::default(),
        Options { empty: true, ..Default::default() },
        Options { now: Some(THEN), limits: true, ..Default::default() },
        Options { max_upload: 1, ..Default::default() },
        Options { real_pushes: true, ..Default::default() },
        Options { names: Some(Arc::new(|_| Vec::new())), ..Default::default() },
        Options { url: url("https://chat.example.com"), ..Default::default() },
        Options { url: url("http://localhost:5173"), ..Default::default() },
        Options { provider: Some(provider::nowhere()), ..Default::default() },
    ] {
        let s = TestServer::with(options).await;
        for client in [s.nobody(), s.nobody().with("host", "chat.example.com"), s.nobody().with("host", "10.0.0.1")] {
            for handle in ["olga", "sanne"] {
                let e = client.fails("auth.demo", json!({"handle": handle})).await;
                let text = format!("This moot ({VERSION}) has no auth.demo. It may be older than your program.");
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "no_operation", text.as_str()));
                let mut other = client.fails("auth.nothing", json!({"handle": handle})).await;
                other.message = other.message.replace("auth.nothing", "auth.demo");
                assert_eq!(e, other);
            }
            assert_eq!(client.call("server.info", json!({})).await["demo"], json!(null));
        }
    }
    let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
    s.nobody().sign_in("auth.demo", json!({"handle": "sanne"})).await;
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
    let router = http::router(s.server.clone()).fallback(moot_web::asset);
    let built =
        [Asset { path: "/index.html", kind: "text/html; charset=utf-8", gzip: false, bytes: b"<!doctype html>" }];
    for path in ["/", "/c/1", "/nothing/here", "/test/c/1"] {
        let has = |res: &Response| res.headers()["content-security-policy"].to_str().unwrap().to_string();
        assert_eq!(has(&answer(&built, &Method::GET, path)), app, "{path}");
        assert_eq!(has(&answer(&[], &Method::GET, path)), not_built, "{path}");
        // And the files that this build has.
        let request = Request::get(path).body(Body::empty()).unwrap();
        let res = router.clone().oneshot(request).await.unwrap();
        assert_eq!(has(&res), if moot_web::ASSETS.is_empty() { not_built } else { app }, "{path}");
    }
}

/// Who opens the address of a file in a browser and cannot have it gets the app, and never JSON. All else gets what it got.
#[tokio::test]
async fn a_file_that_is_not_there_is_a_page_for_a_person() {
    let s = TestServer::start().await;
    let router = moot_web::with_file_pages(http::router(s.server.clone())).fallback(moot_web::asset);
    let file = s.member("ada").await.upload("hi.txt", "text/plain", b"hi").await;
    let ask = async |path: &str, client: &Client, headers: &[(&str, &str)]| {
        let mut request = client.request(Method::GET, path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut request = Request::try_from(request.build().unwrap()).unwrap().map(|_| Body::empty());
        request.extensions_mut().insert(ConnectInfo(client.addr));
        let res = router.clone().oneshot(request).await.unwrap();
        let header = |name| res.headers().get(name).map_or("", |v| v.to_str().unwrap()).to_string();
        let (status, kind, policy) = (res.status().as_u16(), header("content-type"), header("content-security-policy"));
        let body = to_bytes(res.into_body(), 1_000_000).await.unwrap();
        (status, kind, policy, String::from_utf8_lossy(&body).into_owned())
    };
    let (html, json) = ("text/html; charset=utf-8", "application/json");
    let opened: [&[(&str, &str)]; 2] = [
        &[("accept", "text/html,application/xhtml+xml,*/*;q=0.8")], // on plain HTTP a browser says no more
        &[("accept", "*/*"), ("sec-fetch-mode", "navigate")],
    ];
    let within: [&[(&str, &str)]; 3] =
        [&[], &[("accept", "image/avif,image/webp,*/*;q=0.8"), ("sec-fetch-mode", "no-cors")], &[("accept", "*/*")]];
    // Somebody who is not signed in, one for whom the workspace is not there, and one who cannot read the file.
    let (nobody, cara, ben) = (s.nobody(), s.outside("cara", false).await, s.member("ben").await);
    for (client, status) in [(&nobody, 401), (&cara, 404), (&ben, 404)] {
        let app = ask("/test/c/1", client, &[]).await;
        for headers in opened {
            let page = ask(&format!("/test/files/{file}/hi.txt"), client, headers).await;
            assert_eq!((page.0, page.1.as_str()), (status, html));
            assert_eq!((&page.2, &page.3), (&app.2, &app.3), "it is the app, and says nothing about the file");
            // Of a file that never was, and in a workspace that nobody has: the same.
            assert_eq!(ask("/test/files/999/hi.txt", client, headers).await, page);
            assert_eq!(ask("/nowhere/files/1/hi.txt", client, headers).await, page);
        }
        for headers in within {
            let answer = ask(&format!("/test/files/{file}/hi.txt"), client, headers).await;
            assert_eq!((answer.0, answer.1.as_str()), (status, json), "{headers:?}");
        }
    }
    // The literal server routes win before the workspace route and any check of a key.
    for first in ["api", "files"] {
        for suffix in ["1/a", "%31/a%2Fb?key=not-a-real-key"] {
            let answer = ask(&format!("/{first}/files/{suffix}"), &nobody, opened[0]).await;
            assert_eq!((answer.0, answer.1.as_str()), (404, json));
            assert_eq!(serde_json::from_str::<Value>(&answer.3).unwrap()["error"]["message"], "There is nothing here.");
        }
    }
    // Under /assets/ only the page is replaced by an empty missing-asset response.
    let path = "/assets/files/1/a";
    assert_eq!(ask(path, &nobody, opened[0]).await, (404, String::new(), String::new(), String::new()));
    assert_eq!(ask(path, &nobody, &[]).await.0, 401);
    assert_eq!(ask(&format!("{path}?key=not-a-real-key"), &nobody, opened[0]).await.0, 410);
    let missing = ask("/nowhere/files/1/a", &nobody, opened[0]).await;
    for first in ["%61pi", "%66iles", "%61ssets", "API", "settings"] {
        assert_eq!(ask(&format!("/{first}/files/%31/a%2Fb"), &nobody, opened[0]).await, missing);
    }
    // An address of the API is never a page.
    for path in ["/test/api/v1/nothing", "/api/v1/nothing"] {
        assert_eq!(ask(path, &nobody, opened[0]).await.1, json, "{path}");
    }
}

#[test]
fn every_operation_has_tests() {
    let steps = STEPS.iter().map(|step| (step.id, step.who, step.input_schema()));
    for (id, who, schema) in OPS.iter().map(|op| (op.id, op.who, op.input_schema())).chain(steps) {
        let (noun, verb) = id.split_once('.').unwrap();
        let input = sample(id);
        assert!(input.is_object(), "samples.rs: the input of {id} is an object");

        let file = format!("tests/it/ops/{noun}.rs");
        let tests = fs::read_to_string(crates().join("moot-server").join(&file));
        let tests = tests.unwrap_or_else(|_| panic!("{id} has no tests: they go into {file}"));
        let module =
            tests.split("\nmod ").map(|s| s.trim_start_matches("mod ")).find(|s| s.starts_with(&format!("{verb} {{")));
        let module = module.unwrap_or_else(|| panic!("{file} has no `mod {verb}` with the tests of {id}"));

        let has_fields = schema.get("properties").and_then(Value::as_object).is_some_and(|all| !all.is_empty());
        for (name, needed) in [("works", true), ("refused", who != Who::Anyone), ("bad_input", has_fields)] {
            assert!(!needed || module.contains(&format!("fn {name}(")), "{file}: `mod {verb}` needs a test `{name}`");
        }
    }
}

/// Both ways: the document has each row, and nothing else.
#[test]
fn every_operation_is_in_the_spine() {
    let (mut ours, mut listed) = (Vec::new(), Vec::new());
    for op in OPS {
        let words = [format!("{:?}", op.kind), format!("{:?}", op.right)].map(|word| word.to_lowercase());
        ours.push((op.scope == Scope::Server, op.id.to_string(), words));
    }
    for (heading, server) in
        [("Of the server, at `/api/v1/`", true), ("Of a workspace, at `/<workspace>/api/v1/`", false)]
    {
        let rows = spine(heading).into_iter();
        listed.extend(rows.map(|row| (server, code(&row[0]).next().unwrap().into(), [row[1].clone(), row[4].clone()])));
    }
    ours.sort();
    listed.sort();
    assert_eq!(listed, ours, "docs/architecture.md and the table: the place, the id, the kind and the right");
    let mut steps: Vec<_> = STEPS.iter().map(|step| (step.id.to_string(), step.of.to_string())).collect();
    let rows = spine("Steps").into_iter();
    let mut listed: Vec<_> =
        rows.map(|row| (code(&row[0]).next().unwrap().into(), code(&row[3]).next().unwrap().into())).collect();
    steps.sort();
    listed.sort();
    assert_eq!(listed, steps);
}

/// The list is closed: contract.md, section 1, "Steps". What a person could want by itself is an operation.
#[test]
fn the_steps_are_these() {
    let page = doc("design/contract.md");
    let section = page.split("### Steps\n").nth(1).unwrap().split("\n###").next().unwrap();
    let mut listed = BTreeSet::new();
    for row in section.lines().filter(|line| line.starts_with("| `")) {
        let cells: Vec<_> = row.trim_matches('|').split(" | ").map(str::trim).collect();
        let of = code(cells[2]).next().unwrap();
        // An open page of a workspace is `/<workspace>/`, and moot's own list of pages has no name for it.
        listed.extend(code(cells[0]).map(|id| (id.to_string(), cells[1].to_string(), of.to_string())));
    }
    let scope = |scope| if scope == Scope::Server { "server" } else { "workspace" };
    let ours: BTreeSet<_> =
        STEPS.iter().map(|step| (step.id.to_string(), scope(step.scope).to_string(), step.of.to_string())).collect();
    assert_eq!(ours, listed, "contract.md, section 1, and `steps!`");
    assert_eq!((ours.len(), STEPS.len()), (20, 20));

    let pages = fs::read_to_string(crates().join("moot-web/ui/src/app/routes.tsx")).unwrap();
    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    for step in STEPS {
        let known = OPS.iter().any(|op| op.id == step.of) || pages.contains(&format!("\"{}\"", step.of));
        assert!(known, "{} is of {}, which is no operation and no page", step.id, step.of);
        assert!(OPS.iter().all(|op| op.id != step.id), "{} is a row too", step.id);
        let path = if step.scope == Scope::Server { "" } else { "/{workspace}" };
        assert_eq!(document["paths"][format!("{path}/api/v1/{}", step.id)]["post"]["x-step-of"], step.of);
    }
    let marked = document["paths"].as_object().unwrap().values().filter(|one| one["post"].get("x-step-of").is_some());
    assert_eq!(marked.count(), STEPS.len(), "an operation is marked as a step");
}

/// What destroys something asks first, with the names of what it would hit: contract.md, section 1, "Asking first". Tried with the names
/// in the examples of the row.
#[tokio::test]
async fn every_question_has_names() {
    let mut asked = 0;
    for op in OPS {
        let schema = op.input_schema();
        let has = schema.get("properties").is_some_and(|fields| fields.get("sure").is_some());
        assert_eq!(has, op.kind == Kind::Destructive && op.right != Right::Passkey, "{} and its field sure", op.id);
        // What a person has to say yes to asks in another way: `questions` in `signing_in.rs`.
        let has_question = schema.get("properties").is_some_and(|fields| fields.get("question").is_some());
        assert_eq!(has_question, matches!(op.right, Right::Passkey | Right::Browser), "{} and question", op.id);
        for example in op.examples().filter(|_| has) {
            println!("{example}"); // shown when it fails
            let s = TestServer::start().await;
            let (olga, daan) = (s.owner(), s.member("daan").await);
            let typed = example.split(' ').skip(3);
            let mut input: serde_json::Map<String, Value> =
                op.positional.iter().map(|name| name.to_string()).zip(typed.map(Value::from)).collect();
            let mut names = Vec::new();
            // Only a private one asks when somebody leaves it or comes in.
            let public = match op.id {
                "channel.leave" => example.ends_with("design"),
                "channel.add_member" => example.contains("website"),
                _ => true,
            };
            let mut people = vec![olga.id];
            if let Some(handle) = input.get("user").and_then(Value::as_str) {
                names.push(format!("@{handle}"));
                let user = s.member(handle).await.id;
                if op.id == "channel.remove_member" {
                    people.push(user);
                }
            }
            if let Some(name) = input.get("channel").and_then(Value::as_str) {
                names.push(format!("#{name}"));
                if public {
                    s.channel(ChannelKind::Public, name, &people).await;
                } else {
                    s.private(name, &people).await;
                }
            }
            // The number in the example stands for a thing of this server.
            let hello = json!({"channel": "general", "text": "Version 2.4 is live."});
            let id = match op.positional {
                ["message_id"] => {
                    names.extend(["@daan", "#general", "“Version 2.4 is live.”"].map(String::from));
                    Some(daan.call("message.send", hello).await["id"].clone())
                }
                ["file_id"] => {
                    names.extend(["“plan.pdf”", "@daan", "#general"].map(String::from));
                    let id = daan.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
                    daan.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
                    Some(json!(id))
                }
                ["invite_id"] => {
                    names.push("@daan".into());
                    Some(daan.call("invite.create", json!({})).await["invite"]["id"].clone())
                }
                ["token_id"] => {
                    names.extend(["“laptop”", "@olga"].map(String::from));
                    let create = if op.scope == Scope::Server { "account.create_token" } else { "token.create" };
                    Some(olga.call(create, json!({"name": "laptop"})).await["token"]["id"].clone())
                }
                ["webhook_id"] => {
                    names.extend(["“Deploys”", "#general"].map(String::from));
                    Some(olga.call("webhook.create", sample("webhook.create")).await["webhook"]["id"].clone())
                }
                _ => None,
            };
            if let Some(id) = id {
                input.insert(op.positional[0].into(), id);
            }
            let input = Value::Object(input);

            let of_the_server = op.scope == Scope::Server;
            let program = match of_the_server {
                true => olga.with_server_token(May::Manage).await,
                false => olga.with_token_that(May::Manage).await,
            };
            let before = s.app.store.read(newest_seq).await.unwrap();
            if public && ["channel.leave", "channel.add_member"].contains(&op.id) {
                let res = olga.raw(olga.request(Method::POST, &olga.path(op.id)).json(&input)).await;
                assert_eq!(res.status(), 200, "everybody can read it already");
                continue;
            }
            let about = olga.asks(op.id, input.clone()).await;
            assert_eq!(
                (&about["action"], &about["workspace"]),
                (&json!(op.summary()), &json!((!of_the_server).then_some("Test")))
            );
            let lines = about["lines"].to_string();
            assert!(!names.is_empty() && names.iter().all(|name| lines.contains(name)), "{names:?} in {lines}");
            // The sentence has the words of the server only. A terminal asks with the same ones: `asks_first` in `crates/moot`.
            let words: About = serde_json::from_value(about.clone()).unwrap();
            let e = olga.fails(op.id, with(&input, "sure", json!(false))).await;
            assert_eq!(e.message, format!("{} Nothing happened yet. Send sure when you mean it.", words.question()));
            assert_eq!(words.below().last().unwrap() == "In Test.", !of_the_server);

            let path = if of_the_server { "/mcp" } else { "/test/mcp" };
            let tools = mcp::connect_to(&program, path).await;
            let call = CallToolRequestParams::new(op.tool);
            let answer = tools.call_tool(call.with_arguments(input.as_object().cloned().unwrap())).await.unwrap();
            assert_eq!(answer.structured_content.unwrap()["error"]["about"], about);
            assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before, "it asks, and does it all the same");
            // It is still there to be destroyed.
            olga.call(op.id, input).await;
            asked += 1;
        }
    }
    assert_eq!(asked, 11);
}

/// The same input with one more field.
fn with(input: &Value, field: &str, value: Value) -> Value {
    let mut input = input.clone();
    input[field] = value;
    input
}

/// Each field of each input, with what it cannot be: contract.md, section 1, "Errors". The steps too. Over HTTP, and over MCP for what a
/// token opens there, or somebody without one.
#[tokio::test]
async fn every_field_is_checked() {
    let s = TestServer::start().await;
    let olga = s.owner().keeping();
    let (hers, anyones) =
        (mcp::connect(&olga.with_token_that(May::Manage).await).await, mcp::connect_to(&s.nobody(), "/mcp").await);
    let tools = |op: &Op| match (op.scope, op.right, op.who) {
        (Scope::Workspace, Right::Read | Right::Write | Right::Manage | Right::Browser, _) => Some((op.tool, &hers)),
        (Scope::Server, _, Who::Anyone) => Some((op.tool, &anyones)),
        _ => None,
    };
    let refused = async |id: &str, tool: Option<(&'static str, _)>, input: Value, field: &str| {
        let e = olga.fails(id, input.clone()).await;
        let what = format!("{id} with {input}: {}", e.message);
        assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)), "{what}");
        assert!(e.message.contains(field), "{what}");
        for word in ["i64", "u32", "variant", "deserialize", "expected", "untagged", "`"] {
            assert!(!e.message.contains(word), "{what}");
        }
        if let Some((tool, mcp)) = tool {
            let mcp: &RunningService<RoleClient, ()> = mcp;
            let call = CallToolRequestParams::new(tool).with_arguments(input.as_object().cloned().unwrap());
            let answer = mcp.call_tool(call).await.unwrap();
            let error = &answer.structured_content.unwrap()["error"];
            assert_eq!((&error["message"], &error["field"]), (&json!(e.message), &json!(field)), "{tool}");
        }
    };
    let values = [json!(7), json!(1.5), json!("x"), json!(true), json!([]), json!({})];
    let is = |value: &Value, kind: &str| match kind {
        "integer" => value.is_i64(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        _ => panic!("a new kind of field: {kind}"),
    };
    let steps = STEPS.iter().map(|step| (step.id, step.input_schema(), None));
    for (id, schema, tool) in OPS.iter().map(|op| (op.id, op.input_schema(), tools(op))).chain(steps) {
        let with = |name: &str, value: Value| {
            let mut input = sample(id);
            input[name] = value;
            input
        };
        refused(id, tool, with("no_such_field", json!(1)), "no_such_field").await;
        for (name, field) in schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
            let (types, many) = types_of(field);
            assert!(!types.is_empty(), "{id}: {name}");
            for value in &values {
                let fits = types.iter().any(|kind| is(value, kind));
                if many {
                    if !fits {
                        refused(id, tool, with(name, json!([value])), name).await;
                    }
                    if !value.is_array() {
                        refused(id, tool, with(name, value.clone()), name).await;
                    }
                } else if !fits {
                    refused(id, tool, with(name, value.clone()), name).await;
                }
            }
            if field.to_string().contains("\"enum\"") {
                refused(id, tool, with(name, json!("no such word")), name).await;
            }
            // A number that is no id, no time and no place: how few and how many stand in the type.
            if types.iter().eq(["integer"].iter())
                && NUMBERS.contains(&name.as_str())
                && !PLACES.contains(&name.as_str())
            {
                let (least, most) = (field["minimum"].as_i64().unwrap(), field["maximum"].as_i64());
                let most = most.unwrap_or_else(|| panic!("{id}: {name} has no `range` with a max"));
                assert!(least > 0, "{id}: {name}");
                refused(id, tool, with(name, json!(least - 1)), name).await;
                refused(id, tool, with(name, json!(-1)), name).await;
                for more in [most + 1, i64::MAX] {
                    if name == "limit" {
                        assert_eq!(olga.call(id, with(name, json!(more))).await["limit"], most, "{id}");
                    } else {
                        refused(id, tool, with(name, json!(more)), name).await;
                    }
                }
            }
        }
        for name in schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            // Left out, and `null`, which is the same.
            let mut input = sample(id);
            input.as_object_mut().unwrap().remove(name).unwrap();
            refused(id, tool, input, name).await;
            refused(id, tool, with(name, json!(null)), name).await;
        }
    }
    // What somebody else typed does not come back at its full length.
    let e = olga.fails("channel.list", json!({"x".repeat(200_000): 1})).await;
    assert_eq!(e.field, Some("x".repeat(64)));
}

/// Every row, at its own address, with its own words. An operation that is left out fails, and so does a tool by hand.
#[tokio::test]
async fn every_row_is_a_tool() {
    let s = TestServer::start().await;
    let tool = |op: &Op| {
        let hints = json!({
            "readOnlyHint": op.kind == Kind::Query,
            "destructiveHint": matches!(op.kind, Kind::Overwrite | Kind::Destructive),
            "idempotentHint": op.again != Again::Another,
            "openWorldHint": true,
        });
        let details = op.details();
        let text =
            if details.is_empty() { format!("{}.", op.summary()) } else { format!("{}. {details}", op.summary()) };
        let mut tool = json!({
            "name": op.id.replace('.', "_"), "description": text, "inputSchema": op.input_schema(), "annotations": hints,
        });
        // Else Claude Code puts a long text into a file.
        if op.id == "file.download" {
            tool["_meta"] = json!({"anthropic/maxResultSizeChars": 50_000});
        }
        tool
    };
    let page = doc("design/contract.md");
    let quote =
        page.split("It gives these instructions, word for word:\n\n").nth(1).unwrap().split("\n\n").next().unwrap();
    let words: Vec<_> = quote.lines().map(|line| line.strip_prefix("> ").unwrap()).collect();

    let (nobody, bot) = (s.nobody(), s.bot("bot").await);
    for (path, scope, client) in [
        ("/mcp", Scope::Server, &nobody),
        ("/test/mcp", Scope::Workspace, &nobody),
        // The list is the whole table, whatever they may do.
        ("/test/mcp", Scope::Workspace, &bot),
    ] {
        let mcp = mcp::connect_to(client, path).await;
        let ours: Vec<_> = OPS.iter().filter(|op| op.scope == scope || op.id == "server.info").map(tool).collect();
        let listed = json!(mcp.list_all_tools().await.unwrap());
        let names = |tools: &[Value]| tools.iter().map(|one| one["name"].to_string()).collect::<Vec<_>>();
        assert_eq!(names(listed.as_array().unwrap()), names(&ours), "{path}");
        assert_eq!(listed, json!(ours), "{path}");
        assert_eq!(mcp.peer_info().unwrap().instructions.as_deref(), Some(words.join(" ").as_str()));
    }

    // And the document has the same input for each. There a type with a name is a reference, so only the fields are compared here.
    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    for op in OPS {
        let path = if op.scope == Scope::Server { "" } else { "/{workspace}" };
        let post = &document["paths"][format!("{path}/api/v1/{}", op.id)]["post"];
        let mut schema = &post["requestBody"]["content"]["application/json"]["schema"];
        if let Some(name) = schema["$ref"].as_str().and_then(|to| to.strip_prefix("#/components/schemas/")) {
            schema = &document["components"]["schemas"][name];
        }
        let fields =
            |schema: &Value| schema["properties"].as_object().map(|all| all.keys().cloned().collect::<BTreeSet<_>>());
        let own = Value::Object(op.input_schema());
        assert_eq!((fields(schema), &schema["required"]), (fields(&own), &own["required"]), "{}", op.id);
        assert_eq!(post["summary"], op.summary());
        assert_eq!(post["description"].as_str().unwrap_or_default(), op.details());
    }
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

/// Goes through every field with a name that is somewhere in a schema.
fn each_field(schema: &Value, look: &mut impl FnMut(&str, &Value)) {
    match schema {
        Value::Object(all) => {
            schema["properties"].as_object().into_iter().flatten().for_each(|(name, field)| look(name, field));
            all.values().for_each(|one| each_field(one, look));
        }
        Value::Array(all) => all.iter().for_each(|one| each_field(one, look)),
        _ => {}
    }
}

/// The types that a field can have, but for `null`, and whether it is a list of them.
fn types_of(field: &Value) -> (BTreeSet<&str>, bool) {
    let mut types: BTreeSet<_> = field["type"]
        .as_array()
        .into_iter()
        .flatten()
        .chain([&field["type"]])
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(Value::as_str)
        .collect();
    types.extend(field["anyOf"].as_array().into_iter().flatten().flat_map(|one| types_of(one).0));
    types.remove("null");
    if types.contains("array") { (types_of(&field["items"]).0, true) } else { (types, false) }
}

/// Those of [`NUMBERS`] that say where, and not how many.
const PLACES: [&str; 8] = ["after", "around", "before", "counted_to", "seq", "since", "from", "to"];

/// Whole numbers that are no id or timestamp: a place, count, size or duration.
const NUMBERS: [&str; 43] = [
    "after",
    "around",
    "before",
    "counted_to",
    "seq",
    "since", // places
    "begun",
    "browsers",
    "connected",
    "count",
    "days",
    "done",
    "failed",
    "last_hour",
    "limit",
    "manage_days",
    "max_uses",
    "member_count",
    "mention_count",
    "message_count",
    "people_count",
    "reply_count",
    "retry_after",
    "returned",
    "sent",
    "unread_count",
    "uses",
    "waiting", // how many
    "backups",
    "copies",
    "database",
    "files",
    "free",
    "height",
    "log",
    "max_message",
    "max_upload",
    "server",
    "size",
    "wal",
    "width", // how large
    "longest_wait_ms",
    "slowest_ms", // how long
];

/// The fields whose name does not say what is in them: contract.md, section 1, "Names".
fn wrong_names(document: &Value) -> BTreeSet<String> {
    let mut wrong = BTreeSet::new();
    each_field(document, &mut |name, field| {
        let (types, many) = types_of(field);
        // With text beside it, it is a thing by its id or by its name: `channel`.
        let is_number = types.iter().eq(["integer"].iter());
        let is_time = field["format"] == "unix-ms";
        let is_id = is_number && !is_time;
        let ends = |end: &str| name.ends_with(end);
        let right = match name {
            _ if name == "at" || ends("_at") || ends("_until") => is_time,
            _ if ends("url") => types.iter().eq(["string"].iter()),
            _ if ends("_by") => is_id && !many,
            _ if name == "id" || ends("_id") => !is_number || !many,
            _ if ends("_ids") => is_id && many,
            _ => !is_number || NUMBERS.contains(&name),
        };
        if !right {
            wrong.insert(name.to_string());
        }
    });
    wrong
}

#[test]
fn names_have_the_form() {
    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    assert!(wrong_names(&document).is_empty(), "contract.md, section 1, \"Names\": {:?}", wrong_names(&document));
    let mut used = BTreeSet::new();
    each_field(&document, &mut |name, _| _ = used.insert(name.to_string()));
    let old: Vec<_> = NUMBERS.iter().filter(|name| !used.contains(**name)).collect();
    assert!(old.is_empty(), "no field is called so any more: {old:?}");

    // And it sees each of these.
    let time = json!({"type": "integer", "format": "unix-ms"});
    let (number, text) = (json!({"type": ["integer", "null"]}), json!({"type": "string"}));
    for (name, field) in [
        ("avatar", &number),
        ("mentions", &json!({"type": "array", "items": number})),
        ("file_id", &json!({"type": "array", "items": number})),
        ("file_ids", &number),
        ("open_at", &text),
        ("created_at", &number),
        ("expires", &time),
        ("url", &number),
        ("invited_by", &text),
    ] {
        let one = json!({"components": {"schemas": {"One": {"type": "object", "properties": {name: field}}}}});
        assert_eq!(wrong_names(&one).into_iter().collect::<Vec<_>>(), [name]);
    }
}

/// Where the document closes something that a server answers or sends: then one more of it would be a break.
fn closed(document: &Value) -> Vec<String> {
    fn look(at: &str, schema: &Value, document: &Value, seen: &mut BTreeSet<String>, wrong: &mut Vec<String>) {
        if schema.get("enum").is_some() || schema["additionalProperties"] == false {
            wrong.push(at.into());
        }
        // The type of an event that has a name: there is `OtherEvent` for the rest.
        if schema.get("const").is_some() && !at.ends_with("Event.properties.type") {
            wrong.push(at.into());
        }
        if let Some(name) = schema["$ref"].as_str().and_then(|to| to.strip_prefix("#/components/schemas/"))
            && seen.insert(name.into())
        {
            look(name, &document["components"]["schemas"][name], document, seen, wrong);
        }
        match schema {
            Value::Object(all) => {
                all.iter().for_each(|(key, one)| look(&format!("{at}.{key}"), one, document, seen, wrong))
            }
            Value::Array(all) => all.iter().for_each(|one| look(at, one, document, seen, wrong)),
            _ => {}
        }
    }
    let (mut seen, mut wrong) = (BTreeSet::new(), Vec::new());
    let answers =
        document["paths"].as_object().unwrap().iter().flat_map(|(path, all)| {
            all.as_object().unwrap().values().map(move |one| (path.as_str(), &one["responses"]))
        });
    let events = json!({"$ref": "#/components/schemas/Event"});
    for (at, schema) in answers.chain([("events", &events), ("webhooks", &document["webhooks"])]) {
        look(at, schema, document, &mut seen, &mut wrong);
    }
    assert!(
        ["Done", "ApiError", "MessageCreatedEvent", "OtherEvent", "Channel", "Delivered"]
            .iter()
            .all(|name| seen.contains(*name))
    );
    wrong
}

#[test]
fn no_list_is_closed() {
    let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    assert!(closed(&document).is_empty(), "contract.md, section 1, \"What can be added\": {:?}", closed(&document));
    let schemas = &document["components"]["schemas"];
    // What there is today is still to be read, and in an input there is nothing else.
    assert!(schemas["ApiError"]["properties"]["code"]["x-values"].as_array().unwrap().contains(&json!("not_found")));
    assert!(schemas["Channel"]["properties"]["kind"]["description"].as_str().unwrap().contains("`private`"));
    assert_eq!(schemas["Presence"]["enum"], json!(["active", "away"]));

    // And it sees each of these.
    let list = json!({"type": "string", "enum": ["a", "b"]});
    for (path, value) in [
        ("/components/schemas/ReactionAddedEvent/properties/data/properties/emoji", list.clone()),
        ("/components/schemas/ApiError/properties/code", list),
        ("/components/schemas/Done", json!({"type": "object", "additionalProperties": false})),
        ("/components/schemas/Delivered", json!({"type": "object", "additionalProperties": false})),
        ("/components/schemas/Channel/properties/kind", json!({"type": "string", "const": "public"})),
    ] {
        let mut broken = document.clone();
        *broken.pointer_mut(path).unwrap() = value;
        assert_eq!(closed(&broken).len(), 1, "{path}");
    }
}

/// `0.7.0` as three numbers.
fn numbers(version: &str) -> Vec<u32> {
    version.split('.').map(|part| part.parse().unwrap()).collect()
}

/// contract.md, section 1, "What stays": the document against `docs/openapi-released.json`, that of the last release.
#[test]
fn nothing_was_taken_away() {
    let docs = crates().parent().unwrap().join("docs");
    let new: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
    match fs::read_to_string(docs.join("openapi-released.json")) {
        Ok(old) => {
            let old: Value = serde_json::from_str(&old).unwrap();
            let is_promised = numbers(old["info"]["version"].as_str().unwrap())[0] >= 1;
            let changelog = fs::read_to_string(docs.join("../CHANGELOG.md")).unwrap();
            let news = changelog.split("\n## Unreleased\n").nth(1).unwrap().split("\n## ").next().unwrap();
            let said = news
                .split("### Changed for programs\n")
                .nth(1)
                .and_then(|s| s.split("\n### ").next())
                .unwrap_or_default();
            let mut losses = stays::losses(&old, &new);
            losses.retain(|loss| is_promised && !loss.is_step || !said.contains(&format!("`{}`", loss.name)));
            let losses: Vec<_> = losses.iter().map(|loss| format!("`{}` {}", loss.name, loss.what)).collect();
            let how = match is_promised {
                true => "A program counts on it, so it has to stay: contract.md, section 1, \"What stays\"",
                false => "Put it back, or name it in CHANGELOG.md, Unreleased, under \"### Changed for programs\"",
            };
            assert!(losses.is_empty(), "{how}:\n{}", losses.join("\n"));
        }
        // No program could sign in before 0.7.0, so nobody counts on what was there. The release script writes the first one.
        Err(e) => {
            assert!(numbers(VERSION) < vec![0, 7, 0], "docs/openapi-released.json: {e}. The release script writes it")
        }
    }

    // It sees each of these, and nothing else in any of them.
    let schemas = "/components/schemas";
    let send = "/paths/~1{workspace}~1api~1v1~1message.send/post";
    let search = "/paths/~1{workspace}~1api~1v1~1message.search/post";
    let changed = |at: &str, change: &dyn Fn(&mut Value)| {
        let mut other = new.clone();
        change(other.pointer_mut(at).unwrap_or_else(|| panic!("there is no {at}")));
        assert_ne!(other, new, "{at}");
        other
    };
    let without = |at: &str, name: &str| changed(at, &|all| _ = all.as_object_mut().unwrap().remove(name));
    let not_one_of = |at: &str, word: &str| {
        changed(at, &|all| {
            all.as_array_mut().unwrap().retain(|one| one != word && !one.to_string().contains(&format!("{word}\"")))
        })
    };
    let set = |at: &str, value: Value| changed(at, &|one| *one = value.clone());
    let more = |at: &str, value: Value| changed(at, &|all| all.as_array_mut().unwrap().push(value.clone()));
    let field = |at: &str, name: &str, is_required: bool| {
        changed(at, &|one| {
            one["properties"][name] = json!({"type": "string"});
            if is_required {
                one["required"].as_array_mut().unwrap().push(json!(name));
            }
        })
    };
    let codes = format!("{schemas}/ApiError/properties/code/x-values");
    let kinds = format!("{schemas}/Channel/properties/kind/x-values");
    let limit = format!("{schemas}/SearchMessages/properties/limit");
    let before = format!("{schemas}/ListMessages/properties/before");
    let join = "/paths/~1{workspace}~1api~1v1~1channel.join/post/x-moot/again";
    let ways = "/paths/~1{workspace}~1files~1{id}~1{name}/get/security";
    for (names, broken) in [
        // Gone.
        (&["message.send"][..], without("/paths", "/{workspace}/api/v1/message.send")),
        (&["push.key"], without("/paths", "/{workspace}/api/v1/push.key")),
        (&["GET /{workspace}/files/{id}/{name}"], without("/paths", "/{workspace}/files/{id}/{name}")),
        (&["Channel.topic"], without(&format!("{schemas}/Channel/properties"), "topic")),
        (&["message.send.nonce"], without(&format!("{schemas}/SendMessage/properties"), "nonce")),
        (&["reaction.added"], not_one_of(&format!("{schemas}/Event/oneOf"), "ReactionAddedEvent")),
        (
            &["reaction.added.data.emoji"],
            without(&format!("{schemas}/ReactionAddedEvent/properties/data/properties"), "emoji"),
        ),
        (&["ApiError.code.gone"], not_one_of(&codes, "gone")),
        (&["Channel.kind.dm"], not_one_of(&kinds, "dm")),
        (&["channel.set_notify.notify.none"], not_one_of(&format!("{schemas}/Level/enum"), "none")),
        (&["Delivered.missed"], without(&format!("{schemas}/Delivered/properties"), "missed")),
        (
            &["GET /{workspace}/api/v1/events.4408"],
            not_one_of("/paths/~1{workspace}~1api~1v1~1events/get/x-close-codes", "too slow"),
        ),
        // Another type, or another meaning.
        (&["Channel.created_at"], set(&format!("{schemas}/Channel/properties/created_at"), json!({"type": "string"}))),
        (&["Message.text"], set(&format!("{schemas}/Message/properties/text/type"), json!(["string", "null"]))),
        (&["Message.reply_count"], not_one_of(&format!("{schemas}/Message/required"), "reply_count")),
        (
            &["message.send.thread_id"],
            set(&format!("{schemas}/SendMessage/properties/thread_id/type"), json!("string")),
        ),
        (&["message.search.limit"], set(&format!("{limit}/default"), json!(10))),
        (&["message.list.before"], changed(&before, &|one| one["default"] = json!(5))),
        (&["ApiError.code.conflict"], set("/x-errors/6/status", json!(400))),
        (&["channel.join"], set(join, json!("another"))),
        (&["EventPage.items"], not_one_of(&format!("{schemas}/EventPage/properties/items/items/anyOf"), "OtherEvent")),
        // Asks for more.
        (&["message.send.nonce"], more(&format!("{schemas}/SendMessage/required"), json!("nonce"))),
        (&["message.send.mood"], field(&format!("{schemas}/SendMessage"), "mood", true)),
        (&["message.search.limit"], set(&format!("{limit}/maximum"), json!(99))),
        (&["message.search.limit"], set(&format!("{limit}/minimum"), json!(2))),
        (
            &["message.react.emoji", "message.unreact.emoji"],
            changed(&format!("{schemas}/ReactToMessage/properties/emoji"), &|one| one["enum"] = json!(["🎉"])),
        ),
        (&["GET /{workspace}/files/{id}/{name}"], not_one_of(ways, "key")),
        (&["message.send"], set(&format!("{send}/x-moot/right"), json!("manage"))),
        (&["message.search"], set(&format!("{search}/x-moot/who"), json!("admin"))),
        (&["message.send"], set(&format!("{send}/x-moot/asks"), json!("sure"))),
        // An event that was stored before does not have it.
        (&["Message.mood"], field(&format!("{schemas}/Message"), "mood", true)),
        (&["typing.data.mood"], field(&format!("{schemas}/TypingEvent/properties/data"), "mood", true)),
    ] {
        let found = stays::losses(&new, &broken);
        assert_eq!(found.iter().map(|loss| loss.name.as_str()).collect::<Vec<_>>(), names, "{found:?}");
        assert_eq!(found.iter().any(|loss| loss.is_step), names == ["push.key"]);
    }

    // And whatever is only added, or asks for less, is right.
    for wider in [
        changed("/paths", &|all| {
            all["/{workspace}/api/v1/message.pin"] = all["/{workspace}/api/v1/message.send"].clone()
        }),
        field(&format!("{schemas}/Message"), "mood", false),
        field(&format!("{schemas}/SendMessage"), "mood", false),
        // In no event.
        field(&format!("{schemas}/Session"), "mood", true),
        more(&codes, json!("needs_tea")),
        more(&kinds, json!("call")),
        more(&format!("{schemas}/Level/enum"), json!("some")),
        changed(schemas, &|all| {
            all["CallStartedEvent"] = all["TypingEvent"].clone();
            all["CallStartedEvent"]["properties"]["type"]["const"] = json!("call.started");
            let one = json!({"$ref": "#/components/schemas/CallStartedEvent"});
            all["Event"]["oneOf"].as_array_mut().unwrap().push(one);
        }),
        set(&format!("{limit}/maximum"), json!(200)),
        set(&format!("{send}/x-moot/right"), json!("read")),
        set(ways, json!([])),
        set("/paths/~1{workspace}~1api~1v1~1token.revoke/post/x-moot/again", json!("same")),
        // Any text, where it was a list. And nobody left out what was needed, so a `default` for it changes nothing.
        set(&format!("{schemas}/Level"), json!({"type": "string"})),
        changed(&format!("{schemas}/ReactToMessage"), &|one| {
            one["required"].as_array_mut().unwrap().retain(|field| field != "emoji");
            one["properties"]["emoji"]["default"] = json!("👍");
        }),
        set("/paths/~1{workspace}~1api~1v1~1message.delete/post/x-moot/asks", json!(null)),
        // Nobody promised a step.
        set("/paths/~1{workspace}~1api~1v1~1push.key/post/responses", json!({})),
    ] {
        assert_eq!(stays::losses(&new, &wider), BTreeSet::new());
    }
}
