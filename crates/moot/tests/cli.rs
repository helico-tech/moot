//! Runs the built `moot`, as a person does.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use moot_api::{Role, UserKind};
use moot_server::store::{self, NewUser, Store};
use moot_server::{Clock, auth};
use serde_json::Value;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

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
    log: PathBuf,
}

impl Server {
    /// Waits for the line on stdout, which is there although stdout is no terminal.
    fn start(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let log = home.join("log");
        let mut child = moot(home)
            .args(["serve", "--addr", "127.0.0.1:0"])
            .args(args)
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let addr = line.strip_prefix("Listening on http://").and_then(|l| l.strip_suffix('\n'));
        let addr = addr.unwrap_or_else(|| panic!("{line:?}, log: {}", fs::read_to_string(&log).unwrap())).to_string();
        Self { child, stdout, addr, log }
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

        // No operation makes a token yet, so it goes into the database beside the server.
        let token = format!("moot_{}", auth::secret().unwrap());
        let hash = auth::hash(&token);
        let store = Store::open(&data.join("moot.db"), Clock::default()).unwrap();
        let add = store.write(move |tx, _| {
            let now = Clock::default().now();
            let bot =
                NewUser { kind: UserKind::Bot, handle: "bot", name: "Bot", role: Role::Member, password_hash: None };
            let id = store::add_user(tx, &bot, now)?;
            store::add_token(tx, id, "a test", &hash, id, now)
        });
        add.await.unwrap();
        drop(store);

        let mut request = format!("ws://{}/api/v1/events", server.addr).into_client_request().unwrap();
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
        assert!(!log.contains(&token), "{log}");
        assert!(!data.join("moot.db-wal").exists(), "the database was not closed");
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

    // Another folder is no trouble, but the port is. The first one gone, its folder is free again.
    let other = home.path().join("other");
    let out = must_end(moot(home.path()).args(["serve", "--addr", &first.addr, "--data"]).arg(&other));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(out.stderr).starts_with(&format!("Cannot listen on {}: ", first.addr)));
    drop(first);
    assert_eq!(Server::start(home.path(), &[], &[]).healthz().await, "ok");
}

#[tokio::test]
async fn a_newer_database_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("moot.db");
    let store = Store::open(&file, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("PRAGMA user_version = 1000")?)).await.unwrap();
    drop(store);
    let before = fs::read(&file).unwrap();

    let out = must_end(moot(home.path()).args(["serve", "--addr", "127.0.0.1:0", "--data"]).arg(home.path()));
    let error = text(out.stderr.clone());
    assert!(error.starts_with("This data is from a newer moot (database version 1000, this moot knows "), "{error}");
    refused(out, &error);
    assert!(fs::read(&file).unwrap() == before, "the file changed");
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
