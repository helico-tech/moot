//! Runs the built `moot`, as a person does.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use moot_api::{OPS, Role, Scope};
use moot_server::store::{self, Kind, NewUser, Store};
use moot_server::{Clock, auth};
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

/// The authenticator of the server's tests: nobody gets in without one.
#[path = "../../moot-server/tests/it/passkey.rs"]
#[allow(dead_code)] // what only those tests ask of it
mod passkey;

/// `moot` with a home folder of its own, and none of the settings of whoever runs the tests.
fn moot(home: &Path) -> Command {
    let mut moot = Command::new(env!("CARGO_BIN_EXE_moot"));
    moot.env_clear().env("HOME", home).env("XDG_CONFIG_HOME", home.join(".config"));
    moot
}

/// A running `moot serve` on a free port.
struct Server {
    child: Child,
    stdout: BufReader<ChildStdout>,
    addr: String,
    /// What it printed to be set up with: only a server that nobody has set up does.
    setup_link: Option<String>,
    log: PathBuf,
}

impl Server {
    /// One that nobody has set up. Waits for its lines on stdout, which are there although stdout is no terminal.
    fn start(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut server = Self::start_ready(home, args, env);
        let line = server.line();
        let link = line.strip_prefix("Set up moot: ").and_then(|l| l.strip_suffix('\n'));
        server.setup_link = Some(link.unwrap_or_else(|| panic!("{line:?}")).to_string());
        server
    }

    /// One that has somebody in it.
    fn start_ready(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let log = home.join("log");
        let mut child = moot(home)
            .arg("serve")
            .args(args)
            .env("MOOT_ADDR", "127.0.0.1:0")
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut server = Self { child, stdout, addr: String::new(), setup_link: None, log };
        let line = server.line();
        let port = line.strip_prefix("Listening on http://localhost:").and_then(|l| l.strip_suffix('\n'));
        let log = || fs::read_to_string(&server.log).unwrap();
        let port = port.unwrap_or_else(|| panic!("{line:?}, log: {}", log()));
        // What it listens on. The name can stand for more than that.
        server.addr = format!("127.0.0.1:{port}");
        server
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        line
    }

    /// Sends the signal and waits for the end: how it ended, the rest of stdout, and the log.
    async fn end(mut self, signal: &str) -> (ExitStatus, String, String) {
        assert!(Command::new("kill").args([signal, &self.child.id().to_string()]).status().unwrap().success());
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "it still runs after 10 s");
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let mut rest = String::new();
        self.stdout.read_to_string(&mut rest).unwrap();
        (status, rest, fs::read_to_string(&self.log).unwrap())
    }

    /// Where people open it.
    fn url(&self) -> String {
        format!("http://{}", self.addr.replace("127.0.0.1", "localhost"))
    }

    async fn healthz(&self) -> String {
        let res = reqwest::get(format!("http://{}/healthz", self.addr)).await.unwrap();
        assert_eq!(res.status(), 200);
        res.text().await.unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

/// Runs a `moot serve` that must end by itself. One that serves all the same is killed, else the test would never end.
fn must_end(serve: &mut Command) -> Output {
    let mut child = serve.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            panic!("it was not refused: {:?}", child.wait_with_output().unwrap());
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

/// It must fail with exit 1, nothing on stdout and this on stderr.
fn refused(out: Output, why: &str) {
    assert_eq!((out.status.code(), text(out.stdout).as_str(), text(out.stderr).as_str()), (Some(1), "", why));
}

#[test]
fn version() {
    let out = moot(Path::new("/")).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert_eq!(text(out.stdout), concat!("moot ", env!("CARGO_PKG_VERSION"), "\n"));
}

#[tokio::test]
async fn sigterm() {
    for signal in ["-TERM", "-INT"] {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let now = 1_773_325_800_000_i64;
        let env = [("MOOT_DATA", data.to_str().unwrap()), ("MOOT_TEST_NOW", &now.to_string())];
        let server = Server::start(home.path(), &[], &env);
        let server_link = server.setup_link.clone().unwrap();
        assert_eq!(set_up(&server, &server_link).await.0, 200);

        // The token of a bot goes straight into the database: here it is about the stream.
        let token = format!("moot_{}", auth::secret().unwrap());
        let hash = auth::hash(&token);
        let db = data.join("workspaces/1/moot.db");
        let store = Store::open(&db, Kind::Workspace, Clock::default()).unwrap();
        let add = store.write(move |tx, _| {
            let now = Clock::default().now();
            let bot = NewUser { account: None, handle: "bot", name: "Bot", role: Role::Member };
            let id = store::add_user(tx, &bot, now)?;
            store::add_token(tx, id, "a test", &hash, 1, now)
        });
        add.await.unwrap();
        drop(store);

        let mut request = format!("ws://{}/harbour-bikes/api/v1/events", server.addr).into_client_request().unwrap();
        request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (mut stream, _) = connect_async(request).await.unwrap();
        let Some(Ok(Message::Text(ping))) = stream.next().await else { panic!("no ping") };
        let ping: Value = serde_json::from_str(&ping).unwrap();
        assert_eq!((&ping["type"], &ping["at"]), (&"ping".into(), &now.into()));

        let closed = async {
            let Some(Ok(Message::Close(Some(why)))) = stream.next().await else { panic!("no close") };
            assert_eq!((u16::from(why.code), why.reason.as_str()), (1001, "restarting"));
            while let Some(Ok(_)) = stream.next().await {}
        };
        let ((status, stdout, log), ()) = tokio::join!(server.end(signal), closed);
        assert_eq!(status.code(), Some(0), "{log}");
        assert_eq!(stdout, "");
        let setup = server_link.split_once('#').unwrap().1;
        assert!(!log.contains(&token) && !log.contains(setup), "{log}");
        for db in ["server.db-wal", "workspaces/1/moot.db-wal"] {
            assert!(!data.join(db).exists(), "a database was not closed: {db}");
        }
    }
}

#[tokio::test]
async fn one_server_per_folder() {
    let home = tempfile::tempdir().unwrap();
    // Without --data: the folder of the OS, made with its parents.
    let first = Server::start(home.path(), &[], &[]);
    let data = home.path().join(if cfg!(target_os = "macos") {
        "Library/Application Support/moot"
    } else {
        ".local/share/moot"
    });
    assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);

    let out = must_end(moot(home.path()).args(["serve", "--addr", "127.0.0.1:0"]));
    refused(out, &format!("Another moot is already using {}.\n", data.display()));
    assert_eq!(first.healthz().await, "ok");

    // A command that works beside it does.
    let (code, link, _) = run(home.path(), &["setup-link"]);
    assert!(code == Some(0) && link.starts_with("http://localhost:8484/setup#"), "{link}");

    // Another folder is no trouble, but the port is. The first one gone, its folder is free again.
    let other = home.path().join("other");
    let out = must_end(moot(home.path()).args(["serve", "--addr", &first.addr, "--data"]).arg(&other));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(out.stderr).starts_with(&format!("Cannot listen on {}: ", first.addr)));
    drop(first);
    assert_eq!(Server::start(home.path(), &[], &[]).healthz().await, "ok");
}

/// A folder that was there before, and that others may look into: what is in it is still nobody else's to read.
#[tokio::test]
async fn a_folder_open_to_others_has_private_files() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    fs::create_dir(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o755)).unwrap();
    let server = Server::start(home.path(), &["--data", data.to_str().unwrap()], &[]);
    assert_eq!(server.healthz().await, "ok");

    let mode = |entry: fs::DirEntry| {
        (entry.file_name().into_string().unwrap(), entry.metadata().unwrap().permissions().mode() & 0o777)
    };
    let mut files: Vec<_> = fs::read_dir(&data).unwrap().map(|entry| mode(entry.unwrap())).collect();
    files.sort();
    let private = |name: &str| (name.to_string(), 0o600);
    assert_eq!(
        files,
        ["moot.lock", "nowhere.db", "nowhere.db-shm", "nowhere.db-wal", "server.db", "server.db-shm", "server.db-wal",]
            .map(private)
    );
    let link = server.setup_link.clone().unwrap();
    assert_eq!(set_up(&server, &link).await.0, 200);
    for (path, private) in [("workspaces", 0o700), ("workspaces/1", 0o700), ("workspaces/1/moot.db", 0o600)] {
        assert_eq!(fs::metadata(data.join(path)).unwrap().permissions().mode() & 0o777, private, "{path}");
    }
}

#[tokio::test]
async fn a_newer_database_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("server.db");
    let store = Store::open(&file, Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("PRAGMA user_version = 1000")?)).await.unwrap();
    drop(store);
    let before = fs::read(&file).unwrap();

    let out = must_end(moot(home.path()).args(["serve", "--addr", "127.0.0.1:0", "--data"]).arg(home.path()));
    let error = text(out.stderr.clone());
    assert!(error.starts_with("This data is from a newer moot (database version 1000, this moot knows "), "{error}");
    refused(out, &error);
    assert!(fs::read(&file).unwrap() == before, "the file changed");
}

/// Which files are missed is tested in `moot-server`: here that it ends there.
#[tokio::test]
async fn a_missing_database_ends_the_start() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let folder = ["--data", data.to_str().unwrap()];
    let server = Server::start(home.path(), &folder, &[]);
    let link = server.setup_link.clone().unwrap();
    assert_eq!(set_up(&server, &link).await.0, 200);
    server.end("-TERM").await;
    let db = data.join("workspaces/1/moot.db");
    fs::remove_file(&db).unwrap();
    let out = must_end(moot(home.path()).args(["serve", "--addr", "127.0.0.1:0"]).args(folder));
    let why = format!("The data of /harbour-bikes is missing: {}. Put it back from a backup.\n", db.display());
    refused(out, &why);
}

/// Where everything goes is tested in `moot-server`: here what whoever starts it reads.
#[tokio::test]
async fn a_folder_from_before_0_4_0() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    fs::create_dir(&data).unwrap();
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("../moot-server/tests/data/v0.3.0.db");
    fs::copy(&old, data.join("moot.db")).unwrap();
    let folder = ["--data", data.to_str().unwrap()];
    for command in [&["setup-link"][..], &["sign-in-link", "mia"]] {
        let (code, stdout, stderr) = run(home.path(), &[command, &folder].concat());
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{command:?}");
        assert_eq!(stderr, "This folder is from before 0.4.0. Run moot serve on it once.\n");
    }
    assert_eq!(fs::read_dir(&data).unwrap().count(), 1, "it made or moved something");

    let server = Server::start(home.path(), &folder, &[]);
    let link = server.setup_link.clone().unwrap();
    assert_eq!(set_up(&server, &link).await.0, 200);
    let aside = data.join("before-0.4.0");
    let line =
        format!("Data from before 0.4.0 is now in {}. This moot starts new and does not use it.\n", aside.display());
    let log = server.end("-TERM").await.2;
    assert_eq!(log.matches(&line).count(), 1, "{log}");
    assert!(fs::read(aside.join("moot.db")).unwrap() == fs::read(old).unwrap());
    let (_, _, log) = Server::start_ready(home.path(), &folder, &[]).end("-TERM").await;
    assert!(!log.contains("0.4.0"), "it did something at the second start: {log}");
}

/// Browsers have no passkeys at an address of numbers, and a cookie of `localhost` is not one of `127.0.0.1`.
#[tokio::test]
async fn says_localhost() {
    let home = tempfile::tempdir().unwrap();
    // `start` looks for it in the first line.
    let server = Server::start(home.path(), &[], &[]);
    let link = server.setup_link.clone().unwrap();
    assert!(link.starts_with(&format!("{}/setup#", server.url())), "{link}");

    // A page at the number goes there, and whoever wrote a program for it is left alone.
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let at = format!("http://{}", server.addr);
    for path in ["/", "/setup", "/harbour-bikes/c/7?message=3"] {
        let res = http.get(format!("{at}{path}")).send().await.unwrap();
        assert_eq!(
            (res.status().as_u16(), res.headers()["location"].to_str().unwrap()),
            (307, &*format!("{}{path}", server.url()))
        );
        assert_eq!(http.get(format!("{}{path}", server.url())).send().await.unwrap().status(), 200);
    }
    assert_eq!(http.post(format!("{at}/api/v1/server.info")).json(&json!({})).send().await.unwrap().status(), 200);
    assert_eq!(http.get(format!("{at}/api/nothing")).send().await.unwrap().status(), 404);
    assert_eq!(server.healthz().await, "ok");
    assert_eq!(said(server).await, [""; 0]);
}

/// What the log says beside the start and the stop.
async fn said(server: Server) -> Vec<String> {
    let log = server.end("-TERM").await.2;
    let lines = log.lines().filter(|line| !line.starts_with("moot ") && *line != "Stopping");
    lines.map(str::to_string).collect()
}

/// contract.md, section 6, "Where passkeys work": each line at the times it names, and at no other.
#[tokio::test]
async fn says_who_cannot_sign_in() {
    const HTTPS: &str = "Others need HTTPS and a name to sign in: passkeys do not work without. Put Caddy, Tailscale or a \
                         tunnel in front and set MOOT_URL: \
                         https://github.com/helico-tech/moot/blob/main/docs/design/release.md#https-in-front";
    let (here, everywhere) = ("127.0.0.1:0", "0.0.0.0:0");
    let home = tempfile::tempdir().unwrap();
    let start = async |addr: &str, url: &str, more: &[&str]| {
        let mut env = vec![("MOOT_ADDR", addr)];
        env.extend((!url.is_empty()).then_some(("MOOT_URL", url)));
        said(Server::start_ready(home.path(), more, &env)).await
    };
    for (addr, url, https) in [
        (here, "", false),
        (here, "http://localhost:5173", false),
        (here, "https://chat.example.com", false),
        (everywhere, "https://chat.example.com", false),
        (everywhere, "", true),
        (everywhere, "http://localhost:5173", true),
        (here, "http://chat.example.com", true),
        (here, "https://192.168.1.5", true),
    ] {
        let lines = if https { vec![HTTPS] } else { vec![] };
        assert_eq!(start(addr, url, &[]).await, lines, "{addr} {url}");
    }
    assert_eq!(start(everywhere, "", &["--demo"]).await, [HTTPS]);
    let real = "https://chat.example.com";
    assert_eq!(start(everywhere, real, &["--demo"]).await, [""; 0], "its passkeys are made up");

    // Whoever set it up has a passkey for `localhost`, and nobody has one for another name.
    let server = Server::start(home.path(), &["--data", home.path().join("data").to_str().unwrap()], &[]);
    assert_eq!(set_up(&server, &server.setup_link.clone().unwrap()).await.0, 200);
    said(server).await;
    let data = home.path().join("data");
    let add = async |host: &'static str| {
        let store = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
        let sql = format!(
            "INSERT INTO passkeys (account_id, credential_id, data, host, name, created_at, last_used_at)
             VALUES (1, CAST('{host}' AS BLOB), '{{}}', '{host}', 'Safari on Mac', 1, 1)"
        );
        store.write(move |tx, _| Ok(tx.execute_batch(&sql)?)).await.unwrap();
    };
    let folder = ["--data", data.to_str().unwrap()];
    let go_on = "The passkeys on this server are for localhost and do not work at chat.example.com. Run moot sign-in-link \
                 --url https://chat.example.com <your handle>, open the link and make a new passkey. Then make a link for \
                 everybody else in the server settings, under People.";
    for (url, line) in [
        (real, Some(go_on)),
        ("", None),
        ("http://localhost:5173", None),
        // No passkey can be made there: that comes first.
        ("http://chat.example.com", Some(HTTPS)),
    ] {
        assert_eq!(start(here, url, &folder).await, Vec::from_iter(line), "{url}");
    }
    add("chat.example.com").await;
    assert_eq!(start(everywhere, real, &folder).await, [""; 0], "somebody has one there");
}

#[test]
fn a_wrong_setting_is_a_usage_error() {
    let home = tempfile::tempdir().unwrap();
    for url in
        ["chat.example.com", "ftp://chat.example.com", "https://chat.example.com/moot", "https://a@b", "https://"]
    {
        let out = must_end(moot(home.path()).args(["serve", "--addr", "127.0.0.1:0", "--url", url]));
        assert_eq!(out.status.code(), Some(2), "{url}");
        assert!(text(out.stderr).contains("write it like https://chat.example.com"), "{url}");
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0, "it made something");
}

/// Runs a command to its end: the exit code, stdout and stderr.
fn run(home: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = moot(home).args(args).output().unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

#[tokio::test]
async fn the_demo_is_in_memory() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let mut server = Server::start_ready(home.path(), &["--demo"], &[("MOOT_DATA", data.to_str().unwrap())]);
    let url = server.url();
    assert_eq!(server.line(), format!("Open {url} and pick somebody.\n"));

    let version = env!("CARGO_PKG_VERSION");
    let (code, line, stderr) = run(home.path(), &["server", "info", "--json", "--server", &url]);
    assert_eq!((code, stderr.as_str(), line.lines().count()), (Some(0), "", 1), "{line}");
    let mia = "{\"id\":1,\"handle\":\"mia\",\"name\":\"Mia Larsen\",\"role\":\"owner\"}";
    let start = format!("{{\"version\":\"{version}\",\"needs_setup\":false,\"open_at\":null,\"demo\":[{mia},");
    assert!(line.starts_with(&start) && line.ends_with("\"}]}\n"), "{line}");
    // Without --json the same, laid out for people. The flag may also come first.
    let (code, stdout, stderr) = run(home.path(), &["--server", &url, "server", "info"]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    let shown = [format!("version      {version}\n"), "needs setup  no\n".into(), "\n  1   mia  ".into()];
    assert!(shown.iter().all(|part| stdout.contains(part)), "{stdout}");

    // What is of a workspace needs one, and it is the last part of the address. Nobody has signed in here.
    let (code, stdout, stderr) = run(home.path(), &["user", "list", "--server", &url]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert_eq!(stderr, format!("Say which workspace: --server {url}/<workspace>\n"));
    let (code, _, stderr) = run(home.path(), &["user", "list", "--server", &format!("{url}/harbour-bikes/")]);
    assert_eq!((code, stderr), (Some(3), format!("Sign in first: moot login {url}/harbour-bikes\n")));
    let with_one = run(home.path(), &["server", "info", "--json", "--server", &format!("{url}/harbour-bikes")]);
    assert_eq!(with_one.1, line);

    // Every other address is the web app, or the page that says it is not in this build.
    let page = reqwest::get(format!("{url}/nothing/here")).await.unwrap();
    assert_eq!((page.status().as_u16(), &page.headers()["x-content-type-options"]), (200, &"nosniff".parse().unwrap()));
    assert!(page.text().await.unwrap().contains("<title>moot</title>"));
    assert_eq!(reqwest::get(format!("{url}/api/nothing")).await.unwrap().status(), 404);

    let (status, stdout, log) = server.end("-TERM").await;
    assert_eq!((status.code(), stdout.as_str()), (Some(0), ""), "{log}");
    let made: Vec<_> = fs::read_dir(home.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(made, ["log"], "it wrote something");
}

/// Calls an operation as the web app does, with this cookie.
async fn post(server: &Server, op: &str, cookie: &str, body: String) -> reqwest::Response {
    let ours = OPS.iter().any(|row| row.id == op && row.scope == Scope::Server);
    let workspace = if ours { "" } else { "/harbour-bikes" };
    let request = reqwest::Client::new().post(format!("http://{}{workspace}/api/v1/{op}", server.addr)).body(body);
    let request = request.header("content-type", "application/json").header("cookie", cookie);
    // As people open it: at another address nobody signs in.
    let request = request.header("host", server.url().trim_start_matches("http://"));
    request.header("sec-fetch-site", "same-origin").send().await.unwrap()
}

/// Both halves of `setup` or `invite`, as the page does them with the browser: the answer to the first that is refused, or to
/// the second.
async fn come_in(server: &Server, noun: &str, input: Value) -> reqwest::Response {
    let start = post(server, &format!("{noun}.start"), "", input.to_string()).await;
    if start.status() != 200 {
        return start;
    }
    let start: Value = start.json().await.unwrap();
    let (_, credential) = passkey::Passkey::make(&start, &server.url());
    let made = json!({"attempt": start["attempt"], "credential": credential});
    post(server, &format!("{noun}.finish"), "", made.to_string()).await
}

/// Opens a setup link as the page does.
async fn open_setup_link(server: &Server, link: &str) -> reqwest::Response {
    let input = json!({
        "token": link.split_once("/setup#").unwrap().1, "workspace_name": "Harbour Bikes",
        "workspace_address": "harbour-bikes", "handle": "mia", "name": "Mia Larsen",
    });
    come_in(server, "setup", input).await
}

/// The status, and what is said.
async fn set_up(server: &Server, link: &str) -> (u16, Value) {
    let res = open_setup_link(server, link).await;
    (res.status().as_u16(), res.json().await.unwrap())
}

/// An accepted message is on disk: the process is killed at once after the 200th 200, with others on their way.
#[tokio::test]
async fn kill_9() {
    const LIMITS: &[(&str, &str)] = &[("MOOT_TEST_LIMITS", "off")];
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let folder = ["--data", data.to_str().unwrap()];
    let server = Server::start(home.path(), &folder, LIMITS);
    let res = open_setup_link(&server, &server.setup_link.clone().unwrap()).await;
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();

    let (taken, mut accepted) = tokio::sync::mpsc::unbounded_channel();
    for writer in 0..4 {
        let (url, cookie, taken) =
            (format!("http://{}/harbour-bikes/api/v1/message.send", server.addr), cookie.clone(), taken.clone());
        tokio::spawn(async move {
            let http = reqwest::Client::new();
            for n in 0.. {
                let request = http.post(&url).header("cookie", &cookie).header("sec-fetch-site", "same-origin");
                // Once it is killed there is no answer any more.
                let Ok(res) =
                    request.json(&json!({"channel": "general", "text": format!("{writer}/{n}")})).send().await
                else {
                    return;
                };
                assert_eq!(res.status(), 200);
                let Ok(message) = res.json::<Value>().await else { return };
                if taken.send(message["id"].as_i64().unwrap()).is_err() {
                    return;
                }
            }
        });
    }
    drop(taken);
    let mut ids = Vec::new();
    while ids.len() < 200 {
        ids.push(accepted.recv().await.unwrap());
    }
    let status = server.end("-KILL").await.0;
    assert_eq!(status.code(), None, "it ended by itself");
    while let Some(id) = accepted.recv().await {
        ids.push(id); // answered before the end
    }

    let server = Server::start_ready(home.path(), &folder, LIMITS);
    let mut there = std::collections::BTreeSet::new();
    for after in [0, 200, 400] {
        let input = json!({"channel": "general", "after": after, "limit": 200});
        let page: Value = post(&server, "message.list", &cookie, input.to_string()).await.json().await.unwrap();
        there.extend(page["items"].as_array().unwrap().iter().map(|m| m["id"].as_i64().unwrap()));
    }
    let lost: Vec<_> = ids.iter().filter(|id| !there.contains(id)).collect();
    assert!(lost.is_empty(), "{lost:?} were accepted, and are gone");
}

/// testing.md, section 9.5, the last row. A backup and a log that somebody reads let nobody in.
#[tokio::test]
async fn no_secret_is_written_down() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let server = Server::start(home.path(), &["--data", data.to_str().unwrap()], &[]);
    let link = server.setup_link.clone().unwrap();
    let cookie = |res: &reqwest::Response| {
        let cookie = res.headers()["set-cookie"].to_str().unwrap();
        cookie.split(';').next().unwrap().to_string()
    };
    let use_link = |token: &str| json!({"token": token}).to_string();

    let first = cookie(&open_setup_link(&server, &link).await);
    assert_eq!(open_setup_link(&server, &link).await.status(), 409);
    let made: Value = post(&server, "invite.create", &first, "{}".into()).await.json().await.unwrap();
    let invite = made["url"].as_str().unwrap().split_once("/invite#").unwrap().1;
    let join = json!({"token": invite, "handle": "ben", "name": "Ben Okafor"});
    let ben = cookie(&come_in(&server, "invite", join.clone()).await);
    assert_eq!(post(&server, "invite.show", &ben, json!({"token": invite}).to_string()).await.status(), 200);
    assert_eq!(come_in(&server, "invite", join).await.status(), 409);
    // Also where they do not belong, and in what cannot be read.
    let made: Value = post(&server, "account.sign_in_link", &first, "{}".into()).await.json().await.unwrap();
    let link_used = made["url"].as_str().unwrap().split_once("/link#").unwrap().1;
    let (wrong, broken) = ("a wrong token", "{\"token\": \"a broken token\"");
    let bearer = format!("Bearer {}", first.split_once('=').unwrap().1);
    let res = post(&server, "auth.use_link", "", use_link(link_used)).await;
    assert_eq!(res.status(), 200);
    let second = cookie(&res);
    for (op, cookie, body, status) in [
        ("auth.use_link", &first, use_link(wrong), 404),
        ("auth.use_link", &first, broken.into(), 400),
        (link_used, &first, "{}".into(), 404),
        (invite, &first, "{}".into(), 404),
        ("client.boot", &first, "{}".into(), 200),
        ("client.boot", &bearer, "{}".into(), 401),
        ("auth.logout", &first, "{}".into(), 200),
        ("client.boot", &first, "{}".into(), 401),
        ("client.boot", &second, "{}".into(), 200),
    ] {
        assert_eq!(post(&server, op, cookie, body).await.status(), status, "{op}");
    }
    // What a browser answers with a passkey, for the log too: that says why it did not fit.
    let start: Value = post(&server, "auth.start", "", "{}".into()).await.json().await.unwrap();
    let attempt = start["attempt"].as_str().unwrap();
    let answer = json!({"attempt": attempt, "credential": {"id": "what a passkey says", "type": 1}}).to_string();
    assert_eq!(post(&server, "auth.finish", "", answer).await.status(), 400);
    let made: Value = post(&server, "account.sign_in_link", &second, "{}".into()).await.json().await.unwrap();
    let sign_in_link = made["url"].as_str().unwrap().split_once("/link#").unwrap().1;
    // A token: used, sent as what it is not, and typed at the CLI.
    let token = token(&server, &second).await;
    let there = format!("{}/harbour-bikes", server.url());
    assert_eq!(login(home.path(), &there, &token).0, Some(0));
    assert_eq!(run(home.path(), &["send", "general", "hi"]).0, Some(0));
    for (op, cookie) in [(token.as_str(), &second), ("client.boot", &format!("moot_session={token}"))] {
        assert!(post(&server, op, cookie, "{}".into()).await.status().is_client_error());
    }
    // The address of an incoming webhook: used, and sent as what it is not.
    let hook = |input: Value| {
        let (server, second) = (&server, &second);
        async move {
            let made: Value = post(server, "webhook.create", second, input.to_string()).await.json().await.unwrap();
            made["url"].as_str().map(str::to_string)
        }
    };
    let hook_url = hook(json!({"kind": "incoming", "name": "Build bot", "channel": "general"})).await.unwrap();
    let into = hook_url.rsplit_once('/').unwrap().1;
    let built = |to: String| reqwest::Client::new().post(to).body("{\"text\": \"built\"}").send();
    let hooks = format!("http://{}/harbour-bikes/hooks", server.addr);
    assert_eq!(built(format!("{hooks}/{into}")).await.unwrap().status(), 200);
    assert_eq!(built(format!("{hooks}/{into}/more")).await.unwrap().status(), 405);
    assert_eq!(post(&server, into, &second, "{}".into()).await.status(), 404);
    // That of an outgoing one can have a key in it. The database has it, the log says only that nobody answered there.
    let key = "a-key-of-the-receiver";
    assert_eq!(hook(json!({"kind": "outgoing", "url": format!("http://127.0.0.1:1/?key={key}")})).await, None);
    assert_eq!(built(format!("{hooks}/{into}")).await.unwrap().status(), 200);
    // Something for the log: databases that lost a column.
    let workspace = Store::open(&data.join("workspaces/1/moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let start = Instant::now();
    while !fs::read_to_string(&server.log).unwrap().contains("did not arrive") {
        assert!(start.elapsed() < Duration::from_secs(10), "the log says nothing of the outgoing webhook");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    workspace.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE webhooks RENAME COLUMN hash TO x")?)).await.unwrap();
    assert_eq!(built(format!("{hooks}/{into}")).await.unwrap().status(), 500);
    drop(workspace);
    let store = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE accounts RENAME COLUMN server_admin TO x")?)).await.unwrap();
    assert_eq!(post(&server, "account.show", &second, "{}".into()).await.status(), 500);

    let setup = link.split_once('#').unwrap().1;
    let passkey = "what a passkey says";
    let secrets = [setup, invite, sign_in_link, link_used, attempt, passkey, &token, into, wrong, "a broken token"];
    let cookies = [&first, &second, &ben].map(|cookie| cookie.split_once('=').unwrap().1);
    // While it runs, what is new is in the second file. The end moves it into the first.
    drop(store);
    let dbs = ["server.db", "workspaces/1/moot.db"];
    let mut all = dbs.map(|db| (format!("{db}-wal"), fs::read(data.join(format!("{db}-wal"))).unwrap())).to_vec();
    let (_, stdout, log) = server.end("-TERM").await;
    assert_eq!(stdout, "");
    assert!(!log.contains(key), "{log}");
    all.extend(dbs.map(|db| (db.to_string(), fs::read(data.join(db)).unwrap())));
    // Each with something that must be in it.
    let all = all.into_iter().map(|(name, bytes)| (name, bytes, "Mia Larsen"));
    for (name, bytes, known) in all.chain([("the log".to_string(), log.into(), "server_admin")]) {
        let has = |what: &str| bytes.windows(what.len()).any(|part| part == what.as_bytes());
        assert!(has(known), "{name} has no {known:?}");
        for secret in secrets.iter().chain(&cookies) {
            assert!(!has(secret), "{name} has {secret:?}");
        }
    }
}

/// Runs a command with this on stdin.
fn run_with(home: &Path, args: &[&str], stdin: &str) -> (Option<i32>, String, String) {
    let mut moot = moot(home);
    let moot = moot.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = moot.spawn().unwrap();
    // One that ends before it reads has closed it.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let out = child.wait_with_output().unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

fn login(home: &Path, address: &str, token: &str) -> (Option<i32>, String, String) {
    run_with(home, &["login", address], &format!("{token}\n"))
}

/// A new token of whoever has this cookie, as the settings make it.
async fn token(server: &Server, cookie: &str) -> String {
    let made = post(server, "token.create", cookie, "{\"name\": \"laptop\"}".into()).await;
    let made: Value = made.json().await.unwrap();
    made["secret"].as_str().unwrap_or_else(|| panic!("{made}")).to_string()
}

/// A server with the workspace Harbour Bikes, where Mia is signed in on the command line: also her cookie, and the address.
async fn signed_in(home: &Path) -> (Server, String, String) {
    let data = home.join("data");
    let server = Server::start(home, &["--data", data.to_str().unwrap()], &[("MOOT_TEST_LIMITS", "off")]);
    let res = open_setup_link(&server, &server.setup_link.clone().unwrap()).await;
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let there = format!("{}/harbour-bikes", server.url());
    let (code, stdout, stderr) = login(home, &there, &token(&server, &cookie).await);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    let signed_in = "Signed in to Harbour Bikes as @mia. Commands go there when you do not say --server.";
    let make = format!("Make an access token at {there}/settings/tokens and paste it here.");
    assert_eq!(stderr, format!("{make}\n{signed_in}\n"));
    (server, cookie, there)
}

#[tokio::test]
async fn login_and_send() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, there) = signed_in(home).await;
    let url = server.url();
    let ok = |args: &[&str], stdin: &str| {
        let (code, stdout, stderr) = run_with(home, args, stdin);
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{args:?}");
        stdout
    };

    // Nobody else may read the file, whatever was there before.
    let file = home.join(".config/moot/logins.json");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&file), mode(file.parent().unwrap())), (0o600, 0o700));
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let second = token(&server, &cookie).await;
    // The address as somebody may type it.
    assert_eq!(login(home, &format!("{url}/Harbour-Bikes/"), &second).0, Some(0));
    assert_eq!(mode(&file), 0o600);
    let kept = fs::read_to_string(&file).unwrap();
    assert!(kept.contains(&second) && kept.matches("moot_").count() == 1, "one login for one workspace");

    // What is wrong with a login is said, and it does not touch the one that is there.
    let no_token = login(home, &there, "not-a-real-token");
    assert_eq!(no_token.0, Some(2));
    assert!(no_token.2.ends_with("That is no access token. One starts with moot_.\n"), "{}", no_token.2);
    for address in [&there, &format!("{url}/nothing-here")] {
        let (code, _, stderr) = login(home, address, "moot_not-a-real-token");
        assert_eq!(code, Some(3), "{address}");
        assert!(stderr.contains(&format!("This token does not work at {address}. ")), "{stderr}");
    }
    let nowhere = format!("Say which workspace: moot login {url}/<workspace>\n");
    assert_eq!(login(home, &url, &second), (Some(2), String::new(), nowhere));
    let nowhere = "Say which workspace: moot login http://localhost:8484/<workspace>\n".to_string();
    assert_eq!(run(home, &["login"]), (Some(2), String::new(), nowhere));
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);

    // Words that are typed, and words from stdin.
    let sent = ok(&["send", "general", "The new rack is in."], "");
    assert!(sent.contains("@mia") && sent.contains("The new rack is in."), "{sent}");
    ok(&["send", "#general", "-"], "one\ntwo  – “three”\n");
    ok(&["message", "send", "-", "--channel", "general"], "from the long form");
    let sent: Value = serde_json::from_str(&ok(&["send", "general", "--json", "wrogn"], "")).unwrap();
    ok(&["message", "edit", &sent["id"].to_string(), "-"], "wrong");
    let log: Value = serde_json::from_str(&ok(&["log", "general", "--json"], "")).unwrap();
    let texts: Vec<_> = log["items"].as_array().unwrap().iter().map(|one| one["text"].as_str().unwrap()).collect();
    assert_eq!(texts[texts.len() - 4..], ["The new rack is in.", "one\ntwo  – “three”", "from the long form", "wrong"]);

    // To a person: it opens the direct message.
    let invite: Value = post(&server, "invite.create", &cookie, "{}".into()).await.json().await.unwrap();
    let invite = invite["url"].as_str().unwrap().split_once("/invite#").unwrap().1;
    let ben = come_in(&server, "invite", json!({"token": invite, "handle": "ben", "name": "Ben Okafor"})).await;
    assert_eq!(ben.status(), 200);
    ok(&["send", "@ben", "hi"], "");
    let channels = ok(&["channels"], "");
    assert!(channels.contains("#general") && channels.contains("  @ben "), "{channels}");
    assert!(ok(&["log", "general"], "").lines().all(|line| !line.ends_with("  hi")), "it went to the channel");
    let nobody = run(home, &["send", "@nobody", "hi"]);
    assert_eq!((nobody.0, nobody.2.as_str()), (Some(4), "That person doesn’t exist.\n"));

    // The login is for that workspace only: also the same server under another name gets no token.
    for other in [format!("{url}/other"), format!("http://{}/harbour-bikes", server.addr)] {
        let (code, _, stderr) = run(home, &["channels", "--server", &other]);
        assert_eq!((code, stderr), (Some(3), format!("Sign in first: moot login {other}\n")));
    }
    ok(&["channels", "--server", &there], "");
    // `server info` goes there too.
    assert!(ok(&["server", "info"], "").contains(env!("CARGO_PKG_VERSION")));

    // Revoked, it says how to go on.
    let list: Value = serde_json::from_str(&ok(&["token", "list", "--json"], "")).unwrap();
    ok(&["token", "revoke", &list["items"][1]["id"].to_string()], "");
    let (code, _, stderr) = run(home, &["log", "general"]);
    let again = format!("Your token does not work any more. Sign in again: moot login {there}\n");
    assert_eq!((code, stderr), (Some(3), again));

    // A file that somebody broke is not silently somebody who never signed in.
    fs::write(&file, "{").unwrap();
    let (code, _, stderr) = run(home, &["channels"]);
    assert!(code == Some(1) && stderr.starts_with(&format!("Cannot read {}: ", file.display())), "{stderr}");
}

/// A running `moot watch`, whose lines threads collect.
struct Watch {
    child: Child,
    events: mpsc::Receiver<String>,
    notes: mpsc::Receiver<String>,
}

impl Watch {
    /// Waits until it is there: from then on it misses nothing.
    fn start(home: &Path, args: &[&str]) -> Self {
        let mut child =
            moot(home).arg("watch").args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        fn lines(from: impl Read + Send + 'static) -> mpsc::Receiver<String> {
            let (to, lines) = mpsc::channel();
            thread::spawn(move || {
                BufReader::new(from).lines().map_while(Result::ok).try_for_each(|line| to.send(line))
            });
            lines
        }
        let (events, notes) = (lines(child.stdout.take().unwrap()), lines(child.stderr.take().unwrap()));
        let watch = Self { child, events, notes };
        assert_eq!(watch.note(), "Watching Harbour Bikes as @mia. Ctrl+C stops it.");
        watch
    }

    fn note(&self) -> String {
        self.notes.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    fn event(&self) -> Value {
        serde_json::from_str(&self.events.recv_timeout(Duration::from_secs(20)).unwrap()).unwrap()
    }

    /// Its lines up to a message with this text.
    fn until(&self, text: &str) -> Vec<Value> {
        let mut all = Vec::new();
        loop {
            all.push(self.event());
            if all[all.len() - 1]["data"]["message"]["text"] == text {
                return all;
            }
        }
    }

    /// The exit code, and the lines that nobody has looked at.
    fn end(mut self) -> (Option<i32>, Vec<String>, Vec<String>) {
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(10), "it still runs after 10 s");
            thread::sleep(Duration::from_millis(10));
        }
        (self.child.wait().unwrap().code(), self.events.iter().collect(), self.notes.iter().collect())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Writes in `#general`.
async fn say(server: &Server, cookie: &str, text: &str) {
    let res = post(server, "message.send", cookie, json!({"channel": "general", "text": text}).to_string()).await;
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn watch() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, mia, there) = signed_in(home).await;
    let invite: Value = post(&server, "invite.create", &mia, "{}".into()).await.json().await.unwrap();
    let invite = invite["url"].as_str().unwrap().split_once("/invite#").unwrap().1;
    let ben = come_in(&server, "invite", json!({"token": invite, "handle": "ben", "name": "Ben Okafor"})).await;
    let ben = ben.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    // What the lines must be, from the operation.
    let list = |since: &Value| -> Value {
        let since = since.to_string();
        let page = run(home, &["event", "list", "--json", "--limit", "500", "--since", &since]);
        serde_json::from_str(&page.1).unwrap_or_else(|_| panic!("{}", page.2))
    };
    let (_, now, _) = run(home, &["event", "list", "--json"]);
    let start = serde_json::from_str::<Value>(&now).unwrap()["seq"].clone();

    let (all, mine) = (Watch::start(home, &[]), Watch::start(home, &["--mentions", "--json"]));
    say(&server, &ben, "for nobody").await;
    say(&server, &ben, "@mia for you").await;
    say(&server, &mia, "@mia from yourself").await;
    say(&server, &mia, "live").await;
    let mut heard = all.until("live");
    assert!(heard.iter().all(|event| event["type"] != "ping"), "{heard:?}");

    // It happens while the server is away: another one has the folder, at another address.
    let addr = server.addr.clone();
    let data = home.join("data");
    let start_at = |addr: &str| {
        let env = [("MOOT_ADDR", addr), ("MOOT_TEST_LIMITS", "off")];
        Server::start_ready(home, &["--data", data.to_str().unwrap()], &env)
    };
    server.end("-TERM").await;
    let away = format!("Not connected to {there}: restarting. Trying again.");
    assert_eq!([all.note(), mine.note()], [away.clone(), away]);
    let other = start_at("127.0.0.1:0");
    say(&other, &ben, "@mia while you were away").await;
    say(&other, &ben, "for nobody again").await;
    other.end("-TERM").await;
    let server = start_at(&addr);
    assert_eq!([all.note(), mine.note()], ["Connected again."; 2]);
    say(&server, &ben, "@mia live again").await;

    heard.extend(all.until("@mia live again"));
    let texts: Vec<_> = heard.iter().filter_map(|event| event["data"]["message"]["text"].as_str()).collect();
    let said = [
        "for nobody",
        "@mia for you",
        "@mia from yourself",
        "live",
        "@mia while you were away",
        "for nobody again",
        "@mia live again",
    ];
    assert_eq!(texts, said, "each once, and in order");
    assert_eq!(json!(heard), list(&start)["items"], "the same as from the operation");
    let for_me = [mine.event(), mine.event(), mine.event()];
    let for_me: Vec<_> = for_me.iter().map(|event| (&event["type"], &event["data"]["message"]["text"])).collect();
    let created = json!("message.created");
    let wanted = [json!(said[1]), json!(said[4]), json!(said[6])];
    assert_eq!(for_me, wanted.iter().map(|text| (&created, text)).collect::<Vec<_>>());

    // `moot watch | head -1`
    let mut head = moot(home).arg("watch").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut notes = BufReader::new(head.stderr.take().unwrap());
    let mut note = String::new();
    notes.read_line(&mut note).unwrap();
    drop(head.stdout.take());
    say(&server, &ben, "to nobody any more").await;
    assert_eq!(head.wait().unwrap().code(), Some(0));
    note.clear();
    notes.read_to_string(&mut note).unwrap();
    assert_eq!(note, "");

    // The token ends, and so do they.
    let tokens: Value = post(&server, "token.list", &mia, "{}".into()).await.json().await.unwrap();
    let revoke = json!({"token_id": tokens["items"][0]["id"]}).to_string();
    assert_eq!(post(&server, "token.revoke", &mia, revoke).await.status(), 200);
    let again = format!("Your token does not work any more. Sign in again: moot login {there}");
    let (code, _, notes) = all.end();
    assert_eq!((code, notes), (Some(3), vec![again.clone()]));
    let (code, events, notes) = mine.end();
    assert_eq!((code, events), (Some(3), vec![]));
    assert_eq!(notes.len(), 1, "{notes:?}");
    let error: Value = serde_json::from_str(&notes[0]).unwrap();
    assert_eq!((&error["error"]["code"], &error["error"]["message"]), (&json!("unauthorized"), &json!(again)));

    // At the start it does not try for ever: the address may be wrong.
    assert_eq!(run(home, &["watch"]), (Some(3), String::new(), format!("{again}\n")));
    let other = format!("{}/other", server.url());
    let sign_in = format!("Sign in first: moot login {other}\n");
    assert_eq!(run(home, &["watch", "--server", &other]), (Some(3), String::new(), sign_in));
    assert_eq!(run(home, &["watch", "--server", "http://127.0.0.1:1/test"]).0, Some(6));
}

/// While it was away so much time went by that not all is there any more, or a backup was put back.
#[tokio::test]
async fn watch_goes_on_after_a_reset() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, mia, _) = signed_in(home).await;
    let (all, mine) = (Watch::start(home, &[]), Watch::start(home, &["--mentions"]));
    say(&server, &mia, "before").await;
    all.until("before");
    let addr = server.addr.clone();
    server.end("-TERM").await;
    let store = Store::open(&home.join("data/workspaces/1/moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let start_over =
        "DELETE FROM events WHERE seq < (SELECT max(seq) FROM events); UPDATE events SET seq = seq + 1000000";
    store.write(move |tx, _| Ok(tx.execute_batch(start_over)?)).await.unwrap();
    drop(store);
    let env = [("MOOT_ADDR", addr.as_str()), ("MOOT_TEST_LIMITS", "off")];
    let server = Server::start_ready(home, &["--data", home.join("data").to_str().unwrap()], &env);
    for watch in [&all, &mine] {
        assert!(watch.note().starts_with("Not connected to "));
        assert_eq!(watch.note(), "Some of what happened is not there any more. It goes on from now.");
        assert_eq!(watch.note(), "Connected again.");
    }
    say(&server, &mia, "after").await;
    let heard = all.until("after");
    assert_eq!(heard[0]["type"], "reset");
    let messages = heard.iter().filter(|event| event["type"] == "message.created");
    assert_eq!(messages.count(), 1, "{heard:?}");
    assert!(mine.events.try_recv().is_err(), "a reset is no mention");
}

/// Piped, as everything here: data on stdout, and nothing else. How the tables look is tested in `show.rs`.
#[tokio::test]
async fn output() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (_server, ..) = signed_in(home).await;
    assert_eq!(run(home, &["send", "general", "first"]).0, Some(0));
    let hostile = "red \u{1b}[31m\u{1b}]0;title\u{7} \u{202e}txt";
    let (code, sent, _) = run(home, &["send", "general", "red", "--json"]);
    assert_eq!(code, Some(0));
    let id = serde_json::from_str::<Value>(&sent).unwrap()["id"].as_i64().unwrap();
    // The server takes such characters out, so it is put there beside it: the command line trusts no server.
    let store = Store::open(&home.join("data/workspaces/1/moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let write = store.write(move |tx, _| Ok(tx.execute("UPDATE messages SET text = ?1 WHERE id = ?2", (hostile, id))?));
    assert_eq!(write.await.unwrap(), 1);
    assert_eq!(run(home, &["send", "general", "last"]).0, Some(0));

    let (code, stdout, stderr) = run(home, &["log", "general", "--limit", "2"]);
    assert_eq!(code, Some(0));
    assert!(stderr.starts_with("There are older ones: --before ") && stderr.lines().count() == 1, "{stderr}");
    let lines: Vec<_> = stdout.lines().collect();
    assert!(lines.len() == 3 && lines[0].starts_with("id  time "), "{stdout}");
    assert!(lines[1].ends_with("  red \\u{1b}[31m\\u{1b}]0;title\\u{7} \\u{202e}txt"), "{stdout}");
    let words: Vec<_> = lines[2].split_whitespace().collect();
    let [_, day, time, "#general", "@mia", "last"] = words[..] else { panic!("{stdout}") };
    assert!(day.len() == 10 && day.starts_with("20") && time.len() == 6 && time.ends_with('Z'), "{stdout}");

    let (code, stdout, stderr) = run(home, &["log", "general", "--limit", "2", "--json"]);
    assert_eq!((code, stdout.lines().count(), stderr.as_str()), (Some(0), 1, ""), "it is in the JSON");
    assert!(!stdout.contains(['\u{1b}', '\u{202e}']) && stdout.ends_with("}\n"), "{stdout}");
    let page: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!((&page["count"], &page["has_older"]), (&json!(2), &json!(true)));
    assert_eq!(page["items"][0]["text"], hostile);

    let (_, stdout, _) = run(home, &["token", "list", "--json"]);
    let list: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!((&list["count"], &list["limit"], &list["next_cursor"]), (&json!(1), &json!(50), &Value::Null));
    let (code, stdout, stderr) = run(home, &["log", "general", "--after", "999999"]);
    assert_eq!((code, stdout.as_str(), stderr.as_str()), (Some(0), "", "There is nothing to show.\n"));
}

/// `moot log general | head -1`
#[tokio::test]
async fn closed_pipe() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (_server, ..) = signed_in(home).await;
    // More than a pipe holds.
    for _ in 0..30 {
        assert_eq!(run_with(home, &["send", "general", "-"], &"long ".repeat(1500)).0, Some(0));
    }
    for more in [&["--json"][..], &[]] {
        let mut log = moot(home);
        let log = log.args(["log", "general"]).args(more).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = log.spawn().unwrap();
        let mut first = [0; 10];
        child.stdout.take().unwrap().read_exact(&mut first).unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!((out.status.code(), text(out.stderr).as_str()), (Some(0), ""));
    }
}

#[tokio::test]
async fn setup_link() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let folder = ["--data", data.to_str().unwrap()];
    let no_moot = format!("There is no moot in {}. Is the server using another one? Pass --data.\n", data.display());
    assert_eq!(run(home.path(), &["setup-link", folder[0], folder[1]]), (Some(4), String::new(), no_moot));
    assert!(!data.exists(), "it made something");

    // Each start prints another one, and so does the command. Only the latest works.
    let first = Server::start(home.path(), &folder, &[]).setup_link.clone().unwrap();
    let server = Server::start(home.path(), &folder, &[]);
    let second = server.setup_link.clone().unwrap();
    assert!(second.starts_with(&format!("{}/setup#", server.url())) && second != first, "{second}");
    let made = |env: &[(&str, &str)]| {
        let out = moot(home.path()).args(["setup-link"]).args(folder).envs(env.iter().copied()).output().unwrap();
        assert_eq!((out.status.code(), text(out.stderr).as_str()), (Some(0), ""));
        let link = text(out.stdout);
        assert_eq!(link.lines().count(), 1);
        link.trim_end().to_string()
    };
    for (env, start) in [
        (("MOOT_ADDR", "0.0.0.0:80"), "http://localhost:80/setup#"),
        (("MOOT_ADDR", "[::]:81"), "http://localhost:81/setup#"),
        (("MOOT_URL", "https://chat.example.com"), "https://chat.example.com/setup#"),
    ] {
        let link = made(&[env]);
        assert!(link.starts_with(start), "{link}");
    }
    let last = made(&[]);
    for link in [&first, &second] {
        let (status, body) = set_up(&server, link).await;
        assert_eq!((status, &body["error"]["message"]), (404, &json!("This setup link doesn’t work.")));
    }
    assert_eq!(set_up(&server, &last).await.0, 200);

    let done = (Some(5), String::new(), "moot is already set up.\n".to_string());
    assert_eq!(run(home.path(), &["setup-link", folder[0], folder[1]]), done);
    let (_, stdout, log) = server.end("-TERM").await;
    assert_eq!(stdout, "");
    assert!([first, second, last].iter().all(|link| !log.contains(link.split_once('#').unwrap().1)), "{log}");
    // Set up, it prints no link any more.
    let (_, stdout, _) = Server::start_ready(home.path(), &folder, &[]).end("-TERM").await;
    assert_eq!(stdout, "");
}

/// testing.md, section 2.7: beside a running server, which finds the link in the database.
#[tokio::test]
async fn sign_in_link() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let folder = ["--data", data.to_str().unwrap()];
    let make = |handle: &str, more: &[&str]| run(home.path(), &[&["sign-in-link", handle], &folder[..], more].concat());
    let no_moot = format!("There is no moot in {}. Is the server using another one? Pass --data.\n", data.display());
    assert_eq!(make("mia", &[]), (Some(4), String::new(), no_moot));
    assert!(!data.exists(), "it made something");

    let server = Server::start(home.path(), &folder, &[]);
    let nobody = |handle: &str| (Some(4), String::new(), format!("There is nobody called @{handle} on this server.\n"));
    assert_eq!(make("mia", &[]), nobody("mia"));
    assert_eq!(set_up(&server, &server.setup_link.clone().unwrap()).await.0, 200);
    let made = |handle: &str, more: &[&str], start: &str| {
        let (code, link, stderr) = make(handle, more);
        assert_eq!((code, stderr.as_str(), link.lines().count()), (Some(0), "", 1), "{link}");
        let token = link.trim_end().strip_prefix(&format!("{start}/link#")).unwrap_or_else(|| panic!("{link}"));
        assert_eq!(token.len(), 43);
        token.to_string()
    };
    let before = made("mia", &[], "http://localhost:8484");
    let link = made(" @Mia", &["--url", "https://chat.example.com"], "https://chat.example.com");
    assert_eq!(make("ben", &[]), nobody("ben"));

    let sign_in = async |token: &str| post(&server, "auth.use_link", "", json!({"token": token}).to_string()).await;
    assert_eq!(sign_in(&before).await.status(), 404);
    let res = sign_in(&link).await;
    assert_eq!(res.status(), 200);
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    assert_eq!(post(&server, "client.boot", &cookie, "{}".into()).await.status(), 200);
    assert_eq!(sign_in(&link).await.status(), 404);

    // One that is made in the app: the log says who made it and for whom, and no more.
    let own: Value = post(&server, "account.sign_in_link", &cookie, "{}".into()).await.json().await.unwrap();
    let own = own["url"].as_str().unwrap().split_once("/link#").unwrap().1.to_string();
    let (_, stdout, log) = server.end("-TERM").await;
    assert_eq!(stdout, "");
    assert!(log.contains("@mia made a sign-in link for @mia\n"), "{log}");
    assert!([before, link, own].iter().all(|token| !log.contains(token.as_str())), "{log}");
}

/// The new version is installed, and the old server still runs: bringing its database to the new version would break it.
#[tokio::test]
async fn setup_link_leaves_an_older_database_as_it_is() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("server.db");
    drop(Store::open(&file, Kind::Server, Clock::default()).unwrap());
    let store = Store::open(&file, Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("PRAGMA user_version = 0")?)).await.unwrap();
    drop(store);
    let before = fs::read(&file).unwrap();
    let out = moot(home.path()).args(["setup-link", "--data"]).arg(home.path()).output().unwrap();
    refused(out, "This data is from an older moot. Start the server with this version first.\n");
    assert!(fs::read(&file).unwrap() == before, "the file changed");
}

/// One for each code of contract.md, section 1, "Errors".
#[tokio::test]
async fn exit_codes() {
    let home = tempfile::tempdir().unwrap();
    // Each once for people, and once with --json: then the error is one line of JSON.
    let fails = |args: &[&str], exit: i32, code: &str, status: Option<u16>, part: &str| {
        let (got, stdout, stderr) = run(home.path(), args);
        assert_eq!((got, stdout.as_str()), (Some(exit), ""), "{args:?}: {stderr}");
        assert!(stderr.contains(part), "{args:?}: {stderr}");

        let (got, stdout, stderr) = run(home.path(), &[args, &["--json"]].concat());
        assert_eq!((got, stdout.as_str()), (Some(exit), ""), "{args:?}: {stderr}");
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        let mut error: Value = serde_json::from_str(&stderr).unwrap();
        let message = error["error"]["message"].take();
        assert!(message.as_str().unwrap().contains(part), "{message}");
        let rest = json!({"code": code, "message": null, "field": null, "status": status, "retryable": exit == 6});
        assert_eq!(error, json!({ "error": rest }));
    };

    fails(&["server", "info", "--nmae"], 2, "invalid", None, "unexpected argument '--nmae' found");
    fails(&["server", "nothing"], 2, "invalid", None, "unrecognized subcommand 'nothing'");
    let no_url = ["server", "info", "--server", "chat.example.com"];
    fails(&no_url, 2, "invalid", None, "write it like https://chat.example.com/harbour-bikes");
    let deeper = ["server", "info", "--server", "https://chat.example.com/harbour-bikes/c/7"];
    fails(&deeper, 2, "invalid", None, "write it like https://chat.example.com/harbour-bikes");
    let nowhere = ["user", "list", "--server", "https://chat.example.com"];
    fails(&nowhere, 2, "invalid", None, "Say which workspace: --server https://chat.example.com/<workspace>");

    let (code, _, stderr) = run(home.path(), &["server", "--server", "http://127.0.0.1:1"]);
    assert!(code == Some(2) && stderr.contains("requires a subcommand"), "{code:?} {stderr}");

    // Nobody listens on port 1.
    let away = "Can’t reach moot at http://127.0.0.1:1: ";
    fails(&["server", "info", "--server", "http://127.0.0.1:1"], 6, "unavailable", None, away);

    // A proxy whose moot is down.
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", proxy.local_addr().unwrap());
    thread::spawn(move || {
        for client in proxy.incoming() {
            let mut client = client.unwrap();
            // To the end of the request, whose body is `{}`: closing before that would break the connection.
            let (mut asked, mut part) = (Vec::new(), [0; 1024]);
            while !asked.ends_with(b"{}") {
                let size = client.read(&mut part).unwrap();
                assert!(size > 0, "it broke off after {asked:?}");
                asked.extend_from_slice(&part[..size]);
            }
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 7\r\n\r\n<html/>");
        }
    });
    fails(&["server", "info", "--server", &url], 6, "unavailable", None, "is not moot (status 502 Bad Gateway)");

    // What the server says is passed on. Not signed in and not allowed, not there, a state that forbids it, a wrong input.
    let data = home.path().join("data");
    let (server, _, there) = signed_in(home.path()).await;
    let nobody = ["channels", "--server", &format!("{}/other", server.url())];
    fails(&nobody, 3, "unauthorized", Some(401), &format!("Sign in first: moot login {}/other", server.url()));
    fails(&["token", "create", "laptop"], 3, "forbidden", Some(403), "Sign in with a browser to do this.");
    fails(
        &["log", "nothing", "--server", &there],
        4,
        "not_found",
        Some(404),
        "This conversation doesn’t exist, or you’re not in it.",
    );
    let taken = "There is already a channel called #general.";
    let (code, _, stderr) = run(home.path(), &["channel", "create", "general"]);
    assert_eq!((code, stderr), (Some(5), format!("{taken}\n")));
    let (code, _, stderr) = run(home.path(), &["channel", "create", "general", "--json"]);
    let error: Value = serde_json::from_str(&stderr).unwrap();
    let error = &error["error"];
    assert_eq!((code, &error["code"], &error["field"]), (Some(5), &json!("conflict"), &json!("name")));
    assert_eq!((&error["status"], &error["message"]), (&json!(409), &json!(taken)));
    let (code, _, stderr) = run(home.path(), &["log", "general", "--limit", "0", "--json"]);
    let error: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!((code, &error["error"]["field"]), (Some(2), &json!("limit")));

    let store = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE accounts RENAME TO gone")?)).await.unwrap();
    let url = server.url();
    fails(&["server", "info", "--server", &url], 1, "internal", Some(500), "That didn’t work. Try again.");
}
