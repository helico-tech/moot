//! Runs the built `moot`, as a person does.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use moot_api::{May, OPS, Role, STEPS, Scope};
use moot_server::log::is_line;
use moot_server::store::{self, Kind, NewToken, NewUser, Store};
use moot_server::{Clock, auth};
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

/// The authenticator of the server's tests: nobody gets in without one.
#[path = "../../moot-server/tests/it/passkey.rs"]
#[allow(dead_code)] // what only those tests ask of it
mod passkey;
/// One input per operation.
#[path = "../../moot-server/tests/it/samples.rs"]
mod samples;
/// A login provider.
#[path = "../../moot-server/tests/it/small.rs"]
#[allow(dead_code)]
mod small;

#[path = "cli/configuration.rs"]
mod configuration;
#[path = "cli/metrics.rs"]
mod metrics;
#[path = "cli/private.rs"]
mod private;
#[path = "cli/storage.rs"]
mod storage;
#[path = "cli/system.rs"]
mod system;

/// `moot` with a home folder of its own, where it also works, and none of the settings of whoever runs the tests.
fn moot(home: &Path) -> Command {
    let mut moot = Command::new(env!("CARGO_BIN_EXE_moot"));
    moot.env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("MOOT_TEST_ETC", home.join("etc/moot/config.toml"))
        .current_dir(home);
    moot
}

/// A running `moot serve` on a free port.
struct Server {
    child: Child,
    stdout: BufReader<ChildStdout>,
    addr: String,
    /// Only of a server that nobody has set up.
    setup_link: Option<String>,
    log: PathBuf,
}

impl Server {
    /// One that nobody has set up. It says so in its log and has no link in any output, so a command makes that.
    fn start(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut server = Self::start_ready(home, args, env);
        let mut command = moot(home);
        let command = command.arg("setup-link").args(args).envs(env.iter().copied()).env("MOOT_ADDR", &server.addr);
        let out = command.output().unwrap();
        assert!(out.status.success(), "{}", text(out.stderr));
        server.setup_link = Some(text(out.stdout).trim_end().to_string());
        server
    }

    /// One that has somebody in it.
    fn start_ready(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let log = File::create(home.join("log")).unwrap();
        Self::start_with(home, args, env, log)
    }

    /// The same with its log going there.
    fn start_with(home: &Path, args: &[&str], env: &[(&str, &str)], stderr: impl Into<Stdio>) -> Self {
        let child = moot(home)
            .arg("serve")
            .args(args)
            .env("MOOT_ADDR", "127.0.0.1:0")
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .unwrap();
        Self::listening(home, child, env.contains(&("MOOT_LOG_FORMAT", "json")))
    }

    fn listening(home: &Path, mut child: Child, json: bool) -> Self {
        let log = home.join("log");
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut server = Self { child, stdout, addr: String::new(), setup_link: None, log };
        if json {
            // A machine reads it: then stdout is empty.
            until("the server is ready", || {
                let log = fs::read_to_string(&server.log).unwrap();
                let ready = log.lines().find_map(|line| line.split_once("\"address\":\"")?.1.split_once('"'));
                server.addr = ready.map(|(addr, _)| addr.into()).unwrap_or_default();
                ready.is_some()
            });
            return server;
        }
        let line = server.line();
        let port = line.strip_prefix("Listening on http://localhost:").and_then(|l| l.strip_suffix('\n'));
        let log = || fs::read_to_string(&server.log).unwrap_or_default();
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
        (status, rest, fs::read_to_string(&self.log).unwrap_or_default())
    }

    /// When another start follows, stop cleanly so the next log has no warning of a kill.
    fn stop_and_read(mut self) -> String {
        assert!(signal(&self.child.id().to_string(), "-TERM"));
        until("the server stops", || self.child.try_wait().unwrap().is_some());
        assert!(self.child.wait().unwrap().success());
        fs::read_to_string(&self.log).unwrap()
    }

    async fn healthz(&self) -> String {
        let res = reqwest::get(format!("http://{}/healthz", self.addr)).await.unwrap();
        assert_eq!(res.status(), 200);
        res.text().await.unwrap()
    }

    fn addr(&self) -> &str {
        &self.addr
    }

    /// Where people open it.
    fn url(&self) -> String {
        format!("http://{}", self.addr.replace("127.0.0.1", "localhost"))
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

/// What a `moot serve` that did not start says to whoever started it. That stands behind the lines of its log.
fn said_at_last(stderr: &str) -> String {
    let (lines, said): (Vec<_>, Vec<_>) = stderr.split_inclusive('\n').partition(|line| is_line(line.trim_end()));
    let said = said.concat();
    if let Some(last) = lines.last() {
        assert!(last.contains(" ERROR server.not_started moot could not start. reason="), "{stderr}");
        assert!(stderr.ends_with(&said), "{stderr}");
    }
    said
}

/// As the log writes a folder in this home.
fn home_folder(folder: &Path, home: &Path) -> String {
    let own = format!("~/{}", folder.strip_prefix(home).unwrap().display());
    if own.contains(' ') { format!("{own:?}") } else { own }
}

/// It must fail with exit 1, nothing on stdout and this on stderr.
fn refused(out: Output, why: &str) {
    let stderr = said_at_last(&text(out.stderr));
    assert_eq!((out.status.code(), text(out.stdout).as_str(), stderr.as_str()), (Some(1), "", why));
}

/// What the log says, without the times: of `server.setting` only what may be wrong, and nothing of the lines at each start and stop.
fn told(log: &str) -> Vec<String> {
    let usual = ["starting", "waits_for_setup", "ready", "stopping", "stopped"].map(|name| format!("server.{name}"));
    let told = log.lines().filter_map(|line| {
        assert!(is_line(line), "{line:?} in {log}");
        let (event, rest) = line[31..].split_once(' ').unwrap();
        // The helper makes links with the local command. Those have no request number; the link tests check them.
        if usual.iter().any(|one| one == event)
            || (event == "action.done" && (rest.contains(" op=setup-link ") || rest.contains(" op=sign-in-link ")))
        {
            return None;
        }
        let what =
            rest.trim_start().strip_prefix("A setting may be wrong. what=\"").and_then(|what| what.strip_suffix('"'));
        Some(what.map_or_else(|| format!("{event} {}", rest.trim_start()), str::to_string))
    });
    told.collect()
}

/// The first line of `actions` of every server that somebody set up.
const SET_UP: &str = "op=setup.finish by=1 on=account id=1 via=web";

/// What was done, of what the log says. Each has the number of its request, which is another one each time.
fn actions(log: &str) -> Vec<String> {
    let all = told(log);
    all.iter().filter_map(|line| Some(numberless(line.strip_prefix("action.done Done. ")?).to_string())).collect()
}

/// A line without the number of the request at its end, which has to be there.
fn numberless(line: &str) -> &str {
    let (line, number) = line.rsplit_once(" request=").unwrap_or_else(|| panic!("no number: {line}"));
    assert!(moot_api::Number::read(number).is_some(), "{number}");
    line
}

#[test]
fn version() {
    let out = moot(Path::new("/")).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert_eq!(text(out.stdout), concat!("moot ", env!("CARGO_PKG_VERSION"), "\n"));
}

#[test]
fn removed_commands() {
    let home = tempfile::tempdir().unwrap();
    let (code, help, _) = run(home.path(), &["--help"]);
    assert_eq!(code, Some(0));
    assert!(!help.contains("This project"));
    for name in ["init", "start", "stop", "status", "logs"] {
        let why = format!("Unrecognized subcommand '{name}'. moot --help shows how.\n");
        assert_eq!(run(home.path(), &[name]), (Some(2), String::new(), why));
    }
    assert!(!home.path().join(".moot").exists());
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
            let may = May::Write;
            let new = NewToken { user_id: id, name: "a test", hash: &hash, may, manage_until: None, created_by: 1 };
            store::add_token(tx, &new, now)
        });
        add.await.unwrap();
        drop(store);

        let mut request = format!("ws://{}/stroopwafel/api/v1/events", server.addr).into_client_request().unwrap();
        request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (mut stream, _) = connect_async(request).await.unwrap();
        let Some(Ok(Message::Text(there))) = stream.next().await else { panic!("no presence") };
        assert!(there.contains(r#""type":"presence""#), "{there}");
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
        // The end waits for its lines.
        let last: Vec<_> = log
            .lines()
            .rev()
            .filter(|line| !line.contains(" op=setup-link "))
            .take(2)
            .map(|line| line[31..].split(" ms=").next().unwrap())
            .collect();
        assert_eq!(last, ["server.stopped   moot has stopped.", "server.stopping  moot stops. reason=signal"]);
        for db in ["server.db-wal", "workspaces/1/moot.db-wal"] {
            assert!(!data.join(db).exists(), "a database was not closed: {db}");
        }
    }
}

#[tokio::test]
async fn a_second_start_cannot_shrink_a_running_log() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let log = home.path().join("moot.log");
    let args = ["--data", data.to_str().unwrap(), "--log-file", log.to_str().unwrap()];
    let first = Server::start_ready(home.path(), &args, &[]);
    until("the log is ready", || fs::read_to_string(&log).unwrap_or_default().contains("server.ready"));
    let line = fs::read_to_string(&log).unwrap();
    let mut file = File::options().append(true).open(&log).unwrap();
    file.write_all(line.repeat(1_000_000 / line.len() + 1).as_bytes()).unwrap();
    let before = fs::read(&log).unwrap();
    let out = must_end(moot(home.path()).arg("serve").args(args).args(["--log-size", "5MB"]));
    assert!(text(out.stderr).contains("reason=in_use"));
    assert!(fs::read(&log).unwrap() == before);
    assert_eq!(first.healthz().await, "ok");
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
    let folder = home_folder(&data, home.path());
    assert!(text(out.stderr.clone()).contains(&format!(" reason=in_use folder={folder}\n")), "{out:?}");
    refused(out, &format!("Another moot is already using {}.\n", data.display()));
    assert_eq!(first.healthz().await, "ok");

    // A command that works beside it does.
    let (code, link, _) = run(home.path(), &["setup-link"]);
    assert!(code == Some(0) && link.starts_with("http://localhost:8484/setup#"), "{link}");

    // Another folder is no trouble, but the port is. The first one gone, its folder is free again.
    let other = home.path().join("other");
    let out = must_end(moot(home.path()).args(["serve", "--addr", &first.addr, "--data"]).arg(&other));
    assert_eq!(out.status.code(), Some(1));
    assert!(said_at_last(&text(out.stderr)).starts_with(&format!("Cannot listen on {}: ", first.addr)));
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
        [
            "moot.lock",
            "nowhere.db",
            "nowhere.db-shm",
            "nowhere.db-wal",
            "server.db",
            "server.db-shm",
            "server.db-wal",
            "server.state"
        ]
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
    let error = said_at_last(&text(out.stderr.clone()));
    assert!(error.starts_with("This data is from a newer moot (database version 1000, this moot knows "), "{error}");
    refused(out, &error);
    assert!(fs::read(&file).unwrap() == before, "the file changed");
}

/// hosting.md, section 3: the folder, the user and what to do, on one line.
#[test]
fn a_folder_that_cannot_be_written() {
    let id = |what| text(Command::new("id").arg(what).output().unwrap().stdout).trim().to_string();
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let mode = |mode| fs::set_permissions(&data, fs::Permissions::from_mode(mode)).unwrap();
    let start = |data: &Path, give: &str| {
        let out = must_end(moot(home.path()).args(["serve", "--addr", "127.0.0.1:0", "--data"]).arg(data));
        let why = format!(
            "moot cannot write in {}. It runs as the user {} ({}). {give} to that user, or name another folder with \
             --data.\n",
            data.display(),
            id("-un"),
            id("-u")
        );
        // The log goes to other people than the sentence, so it does not say who runs it.
        let folder = home_folder(data, home.path());
        let log = text(out.stderr.clone()).replace(&why, "");
        assert!(log.ends_with(&format!(" reason=folder folder={folder}\n")) && !log.contains(&id("-un")), "{log}");
        refused(out, &why);
    };
    fs::create_dir(&data).unwrap();
    mode(0o500);
    let give = "Give the folder and what is in it";
    start(&data, give);
    start(&data.join("moot"), "Make the folder and give it");
    assert_eq!(fs::read_dir(&data).unwrap().count(), 0, "it made something");
    // One that this user could write in once.
    mode(0o700);
    File::create(data.join("moot.lock")).unwrap();
    mode(0o500);
    start(&data, give);
    assert_eq!(fs::read_dir(&data).unwrap().count(), 1, "it made something");

    // One that was given to this user without what is in it.
    mode(0o700);
    File::create(data.join("server.db")).unwrap();
    fs::set_permissions(data.join("server.db"), fs::Permissions::from_mode(0o400)).unwrap();
    start(&data, give);

    // A command beside the server says so too, and not that there is no moot.
    mode(0o000);
    let (code, stdout, stderr) = run(home.path(), &["setup-link", "--data", data.to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (Some(1), ""));
    let why = format!("Cannot open {}: ", data.join("server.db").display());
    assert!(stderr.starts_with(&why) && stderr.lines().count() == 1, "{stderr}");
    mode(0o700);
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
    let why = format!("The data of /stroopwafel is missing: {}. Put it back from a backup.\n", db.display());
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
    for command in [&["setup-link"][..], &["sign-in-link", "sanne"]] {
        let (code, stdout, stderr) = run(home.path(), &[command, &folder].concat());
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{command:?}");
        assert_eq!(stderr, "This folder is from before 0.4.0. Run moot serve on it once.\n");
    }
    assert_eq!(fs::read_dir(&data).unwrap().count(), 1, "it made or moved something");

    let server = Server::start(home.path(), &folder, &[("MOOT_LOG_SLOW", "off")]);
    let link = server.setup_link.clone().unwrap();
    assert_eq!(set_up(&server, &link).await.0, 200);
    let aside = data.join("before-0.4.0");
    let old_data = "server.old_data Data from before 0.4.0 was put aside. This moot starts new and does not use it. \
                folder=~/data/before-0.4.0";
    let log = server.end("-TERM").await.2;
    let told = told(&log);
    let rest: Vec<_> = told[1..].iter().map(|line| numberless(line)).collect();
    let signed_in = "auth.signed_in Signed in. account=1 with=passkey op=setup.finish via=web";
    assert_eq!((told[0].as_str(), rest), (old_data, vec![&format!("action.done Done. {SET_UP}"), signed_in]));
    assert!(fs::read(aside.join("moot.db")).unwrap() == fs::read(old).unwrap());
    let (_, _, log) = Server::start_ready(home.path(), &folder, &[]).end("-TERM").await;
    assert!(!log.contains("before 0.4.0"), "it did something at the second start: {log}");
}

/// docs/design/log.md, section 2: what the settings of the log do, and where they can stand.
#[tokio::test]
async fn settings_of_the_log() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let data = home.join("data");
    let folder = ["--data", data.to_str().unwrap()];
    // A name without HTTPS, for one warning.
    let wrong_url = ["--url", "http://chat.example.com"];
    let events = async |more: &[&str], env: &[(&str, &str)]| {
        let args = [&folder[..], &wrong_url, more].concat();
        let server = Server::start_ready(home, &args, env);
        server.healthz().await;
        let log = server.end("-TERM").await.2;
        let event = |line: &str| line[24..].split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        log.lines().map(event).collect::<Vec<_>>()
    };
    let usual = [
        "INFO server.starting",
        "INFO server.waits_for_setup",
        "WARN server.setting",
        "INFO server.ready",
        "INFO server.stopping",
        "INFO server.stopped",
    ];
    assert_eq!(events(&[], &[]).await, usual);
    assert_eq!(events(&["--log", "info"], &[("MOOT_LOG", "error")]).await, usual);
    assert_eq!(events(&["--log", "warn"], &[]).await, ["WARN server.setting"]);
    assert_eq!(events(&[], &[("MOOT_LOG", "warn")]).await, ["WARN server.setting"]);
    assert_eq!(events(&["--log", "error"], &[]).await, [""; 0]);
    assert_eq!(events(&["--log", "error, server=info"], &[]).await, usual);
    let debug = events(&["--log", "debug"], &[]).await;
    assert!(usual.iter().all(|one| debug.iter().any(|event| event == one)), "{debug:?}");

    // For a machine: every line of all it says is an object, and stdout is empty.
    let args = [&folder[..], &wrong_url, &["--log-format", "json", "--max-upload", "1MB"]].concat();
    let mut serve = moot(home);
    serve.arg("serve").args(&args).env("MOOT_ADDR", "127.0.0.1:0").stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = serve.spawn().unwrap();
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines().map(Result::unwrap);
    let of = |line: String| serde_json::from_str::<Value>(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
    let start: Vec<_> = lines.by_ref().take(4).map(of).collect();
    assert_eq!(start[0]["event"], "server.starting");
    assert_eq!((&start[2]["level"], &start[2]["message"]), (&json!("warn"), &json!("A setting may be wrong.")));
    assert!(start[3]["address"].as_str().unwrap().starts_with("127.0.0.1:"), "{start:?}");
    assert!(signal(&child.id().to_string(), "-TERM"));
    let end: Vec<_> = lines.map(of).map(|line| line["event"].clone()).collect();
    assert_eq!(end, ["server.stopping", "server.stopped"]);
    let out = child.wait_with_output().unwrap();
    assert_eq!((out.status.code(), text(out.stdout).as_str()), (Some(0), ""));

    // A service sets the file in the environment. The reason is in that file, not in what the host wrote.
    let file = home.join("config.toml");
    fs::write(&file, "data = \"~/data\"\nlog_file = \"~/mine.log\"\n").unwrap();
    let args = ["--config", file.to_str().unwrap()];
    let server = Server::start_ready(home, &args, &[("MOOT_LOG_FILE", "service.log")]);
    assert!(server.end("-TERM").await.2.is_empty());
    let log = fs::read_to_string(home.join("service.log")).unwrap();
    assert!(log.contains("MOOT_LOG_FILE counts, and not log_file in line 2 of ~/config.toml."), "{log}");
    assert!(!home.join("mine.log").exists());

    let levels = "Write error, warn, info or debug";
    for (args, why) in [
        (["--log", "loud"], levels),
        (["--log", "info,http=loud"], levels),
        (["--log", "info,mail=debug"], "There are server, http, auth, db, files, stream, push, hook, app, action"),
        (["--log-format", "xml"], "text or json"),
        (["--log-size", "4999999"], "5MB to 100GB"),
        (["--log-size", "101GB"], "5MB to 100GB"),
        (["--log-slow", "soon"], "200ms or 2s, or off"),
    ] {
        let (code, stdout, stderr) = run_in(moot(home).arg("serve").args(folder).args(args), &[]);
        assert_eq!((code, stdout.as_str(), stderr.lines().count()), (Some(2), "", 1), "{stderr}");
        assert!(stderr.starts_with(&format!("{}: ", args[0])) && stderr.contains(why), "{stderr}");
    }
}

/// From when on an answer is slow, or never. To set up a server takes more than a millisecond, and no hour.
#[tokio::test]
async fn how_slow_is_slow() {
    for (slow, is_slow) in [("1ms", true), ("off", false), ("3600s", false)] {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let server = Server::start(home.path(), &["--data", data.to_str().unwrap()], &[("MOOT_LOG_SLOW", slow)]);
        assert_eq!(set_up(&server, server.setup_link.as_ref().unwrap()).await.0, 200);
        let log = server.end("-TERM").await.2;
        let mut lines = log.lines();
        let found = lines.any(|line| line.contains(" http.slow ") && line.contains(" op=setup.finish "));
        assert_eq!(found, is_slow, "{slow}: {log}");
    }
}

/// Somebody who stops to read their log, or a full disk behind it, does not hold up the chat.
#[tokio::test]
async fn a_log_that_nobody_reads() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    // Nothing more goes into it, from the first line on.
    let (mut full, _nobody) = UnixStream::pair().unwrap();
    full.set_nonblocking(true).unwrap();
    while full.write(&[b'x'; 1024]).is_ok() {}
    while full.write(b"x").is_ok() {}
    full.set_nonblocking(false).unwrap();
    let folder = ["--data", data.to_str().unwrap()];
    let server = Server::start_with(home.path(), &folder, &[("MOOT_LOG", "debug")], OwnedFd::from(full));
    let link = run(home.path(), &["setup-link", folder[0], folder[1]]).1;
    let res = open_setup_link(&server, link.trim_end()).await;
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let since = Instant::now();
    for n in 0..20 {
        say(&server, &cookie, &format!("hello {n}")).await;
    }
    assert!(since.elapsed() < Duration::from_secs(3), "{:?}", since.elapsed());
    // It waits a second for the last lines, and no longer.
    let since = Instant::now();
    assert_eq!(server.end("-TERM").await.0.code(), Some(0));
    assert!(since.elapsed() < Duration::from_secs(4), "{:?}", since.elapsed());
}

/// The journal of systemd takes the level from the front of a line. A program inherits the variable that says so, also when its
/// stderr goes to a file.
#[test]
fn the_journal() {
    let home = tempfile::tempdir().unwrap();
    let lines = |of: &dyn Fn(&File) -> String, more: &[&str]| {
        let file = home.path().join("log");
        let log = File::create(&file).unwrap();
        let mut serve = moot(home.path());
        serve.args(["serve", "--demo", "--addr", "127.0.0.1:0"]).args(more).env("JOURNAL_STREAM", of(&log));
        let mut child = serve.stdout(Stdio::null()).stderr(log).spawn().unwrap();
        until("it is ready", || fs::read_to_string(&file).unwrap().contains("server.ready"));
        assert!(signal(&child.id().to_string(), "-TERM"));
        child.wait().unwrap();
        fs::read_to_string(&file).unwrap()
    };
    let fits = |log: &File| {
        let about = log.metadata().unwrap();
        format!("{}:{}", about.dev(), about.ino())
    };
    for more in
        [&["--url", "http://chat.example.com"][..], &["--url", "http://chat.example.com", "--log-format", "json"]]
    {
        let log = lines(&fits, more);
        for line in log.lines() {
            let (level, line) = line.split_at(3);
            assert_eq!(level, if line.contains("server.setting") { "<4>" } else { "<6>" }, "{log}");
            // The journal has the time of each line.
            assert!(
                ["{\"time\"", "INFO  server.", "WARN  server."].iter().any(|start| line.starts_with(start)),
                "{log}"
            );
        }
        assert!(log.contains("<4>"), "{log}");
        let log = lines(&|_| "1:2".into(), more);
        assert!(log.lines().all(is_line), "{log}");
    }
}

/// The setup link makes whoever has it the first server admin, so it stands where somebody looks and in no file. So do colours.
#[test]
fn at_a_terminal_only() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data").display().to_string();
    let folder = ["--data", data.as_str()];
    let shown = serve_at_a_terminal(home.path(), &folder, &[], "/setup#");
    assert!(shown.contains("\nSet up moot: http://localhost:"), "{shown}");
    assert!(shown.contains("\x1b[") && !shown.contains("waits_for_setup"), "{shown:?}");
    let shown = serve_at_a_terminal(home.path(), &folder, &[("NO_COLOR", "1")], "/setup#");
    assert!(!shown.contains("\x1b[") && shown.contains(" INFO  server.ready     moot is ready. "), "{shown:?}");
    let shown = serve_at_a_terminal(home.path(), &[&folder[..], &["--log-format", "json"]].concat(), &[], "/setup#");
    assert!(!shown.contains("\x1b[") && shown.contains("\"event\":\"server.ready\""), "{shown:?}");
    let out = File::create(home.path().join("out")).unwrap();
    let mut serve = moot(home.path());
    serve.arg("serve").args(folder).args(["--addr", "127.0.0.1:0"]).stdout(out).stderr(Stdio::null());
    let mut server = serve.spawn().unwrap();
    let said = || fs::read_to_string(home.path().join("out")).unwrap();
    until("it listens", || said().ends_with('\n'));
    assert!(signal(&server.id().to_string(), "-TERM"));
    assert_eq!(server.wait().unwrap().code(), Some(0));
    assert!(said().starts_with("Listening on http://localhost:") && said().lines().count() == 1, "{}", said());
}

/// Browsers have no passkeys at an address of numbers, and a cookie of `localhost` is not one of `127.0.0.1`.
#[tokio::test]
async fn says_localhost() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), &[], &[]);
    let link = server.setup_link.clone().unwrap();
    assert!(link.starts_with(&format!("{}/setup#", server.url())), "{link}");

    // A page at the number goes there, and whoever wrote a program for it is left alone.
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let at = format!("http://{}", server.addr);
    for path in ["/", "/setup", "/stroopwafel/c/7?message=3"] {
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
    told(&server.end("-TERM").await.2)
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
    for most in ["0", "-1", "50 TB", "50000000000000000000"] {
        let mut serve = moot(home.path());
        let out = must_end(serve.args(["serve", "--addr", "127.0.0.1:0"]).env("MOOT_MAX_UPLOAD", most));
        let why = "MOOT_MAX_UPLOAD: write it like 50MB, 2GB, or as a number of bytes\n";
        assert_eq!((out.status.code(), said_at_last(&text(out.stderr)).as_str()), (Some(2), why), "{most:?}");
    }
    let out = must_end(moot(home.path()).args(["serve", "--demo", "--config", "x.toml"]));
    assert_eq!(out.status.code(), Some(2), "the demo reads no file");
    // One that a compose file left empty is none. Only the demo starts without a folder.
    let empty = [("MOOT_MAX_UPLOAD", ""), ("MOOT_URL", ""), ("MOOT_OIDC_NAME", " ")];
    drop(Server::start_ready(home.path(), &["--demo"], &empty));
    fs::remove_file(home.path().join("log")).unwrap();
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0, "it made something");
}

/// Runs a command to its end: the exit code, stdout and stderr.
fn run(home: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    run_in(moot(home).args(args), &[])
}

/// The same with these variables. Of `serve`, which has to end by itself, what it says to whoever started it.
fn run_in(moot: &mut Command, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let out = moot.envs(env.iter().copied()).output().unwrap();
    let mut stderr = text(out.stderr);
    if moot.get_args().any(|arg| arg == "serve") {
        stderr = said_at_last(&stderr);
    }
    (out.status.code(), text(out.stdout), stderr)
}

fn required_environment(page: &str) -> Option<&str> {
    let mut lines = page.lines().filter_map(|line| line.strip_prefix("# Required environment: "));
    let names = lines.next();
    assert!(lines.next().is_none(), "more than one list of required variables");
    names
}

#[test]
fn database_settings_are_private_and_checked_even_with_a_config_file() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config.toml");
    fs::write(&file, "max_upload = \"20MB\"\n").unwrap();
    let args = ["config", "--config", "config.toml"];
    let postgres = ("MOOT_DATABASE", "postgres");
    let sqlite = ("MOOT_DATABASE", "sqlite");
    let url = ("MOOT_POSTGRES_URL", "postgresql://moot:not-a-real-password@db.example.invalid/team");
    let init = ("MOOT_POSTGRES_INIT", "1");
    for vars in [&[sqlite][..], &[postgres, url], &[postgres, url, init]] {
        let (code, shown, warning) = run_in(moot(home.path()).args(args), vars);
        assert_eq!((code, warning.as_str()), (Some(0), ""));
        assert!(shown.contains("\nmax_upload = \"20MB\""));
        assert!(shown.contains(&format!("\ndatabase = \"{}\"", vars[0].1)) && shown.contains("# MOOT_DATABASE\n"));
        assert_eq!(shown.contains("# MOOT_POSTGRES_URL, not shown"), vars.contains(&url));
        assert_eq!(shown.contains("# MOOT_POSTGRES_INIT, not shown"), vars.contains(&init));
        assert_eq!(required_environment(&shown), vars.contains(&url).then_some("MOOT_POSTGRES_URL"));
        assert!(!shown.contains("not-a-real-password") && !shown.contains("db.example.invalid"));
    }
    for vars in [
        &[("MOOT_DATABASE", "")][..],
        &[("MOOT_DATABASE", "not-a-real-backend")],
        &[url],
        &[init],
        &[sqlite, url],
        &[sqlite, ("MOOT_POSTGRES_INIT", "")],
        &[postgres],
        &[postgres, ("MOOT_POSTGRES_URL", "")],
        &[postgres, ("MOOT_POSTGRES_URL", "not-a-real-url")],
        &[postgres, ("MOOT_POSTGRES_URL", "postgresql://moot@db.example.invalid/team\n")],
        &[postgres, url, ("MOOT_POSTGRES_INIT", "")],
        &[postgres, url, ("MOOT_POSTGRES_INIT", "0")],
        &[postgres, url, ("MOOT_POSTGRES_INIT", "not-a-real-flag")],
    ] {
        let (code, shown, warning) = run_in(moot(home.path()).args(args), vars);
        assert_eq!((code, shown.as_str()), (Some(2), ""));
        assert!(warning.contains("MOOT_") && !warning.contains("not-a-real"));
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1, "config made something");
}

#[test]
fn a_bad_postgres_url_never_opens_sqlite_or_appears_in_the_log() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    for args in [&["serve", "--addr", "127.0.0.1:0"][..], &["setup-link"], &["sign-in-link", "sanne"]] {
        let out = must_end(
            moot(home.path())
                .args(args)
                .arg("--data")
                .arg(&data)
                .env("MOOT_LOG_FILE", "server.log")
                .env("MOOT_DATABASE", "postgres")
                .env("MOOT_POSTGRES_URL", "postgresql://moot:not-a-real-password@db.example.invalid/"),
        );
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let why = text(out.stderr);
        assert!(why.contains("MOOT_POSTGRES_URL"));
        assert!(!why.contains("not-a-real-password") && !why.contains("db.example.invalid"));
        assert!(!data.exists() && !home.path().join("server.log").exists());
    }
}

#[test]
fn upload_settings_keep_credentials_private_and_refuse_fallback() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let secret = "not-a-real-secret";
    let vars = [
        ("MOOT_UPLOADS", "s3"),
        ("MOOT_UPLOAD_PREFIX", "team-test"),
        ("MOOT_S3_BUCKET", "example-private-uploads"),
        ("AWS_REGION", "eu-west-1"),
        ("AWS_ACCESS_KEY_ID", "not-a-real-key"),
        ("AWS_SECRET_ACCESS_KEY", secret),
    ];
    let config = |more: &[(&str, &str)]| run_in(moot(home.path()).arg("config").envs(vars), more);
    let (code, shown, warning) = config(&[]);
    assert_eq!((code, warning.as_str()), (Some(0), ""));
    assert!(!shown.contains("not-a-real"), "{shown}");
    for (name, _) in vars {
        assert!(!shown.contains(&format!("{name} is no setting")));
    }
    for (name, value) in &vars[..4] {
        let line = shown.lines().find(|line| line.ends_with(&format!("# {name}"))).unwrap();
        assert!(line.contains(&format!("= \"{value}\"")), "{line}");
    }
    for (name, _) in &vars[4..] {
        assert!(shown.contains(&format!("# {name}, not shown")), "{shown}");
    }
    assert_eq!(required_environment(&shown), Some("AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY"));
    assert_eq!(config(&[("AZURE_STORAGE_SAS_TOKEN", "not-a-real-sas")]), (code, shown, warning));
    let (code, shown, warning) = config(&[("MOOT_UPLOAD_INIT", "1")]);
    assert_eq!((code, warning.as_str()), (Some(0), ""));
    assert!(shown.contains("# MOOT_UPLOAD_INIT, not shown") && !shown.contains("not-a-real"));
    assert_eq!(required_environment(&shown), Some("AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY"));
    for value in ["", "0", "not-a-real-flag"] {
        let (code, shown, why) = config(&[("MOOT_UPLOAD_INIT", value)]);
        assert_eq!((code, shown.as_str()), (Some(2), ""));
        assert!(why.contains("MOOT_UPLOAD_INIT") && !why.contains("not-a-real"), "{why}");
    }
    let (code, shown, warning) = config(&[("MOOT_S3_REGION", "eu-west-1"), ("MOOT_S3_SECRET_ACCESS_KEY", secret)]);
    assert_eq!((code, warning.as_str()), (Some(0), ""));
    assert!(shown.contains("# MOOT_S3_REGION\n") && shown.contains("# MOOT_S3_SECRET_ACCESS_KEY,"));
    assert_eq!(required_environment(&shown), Some("AWS_ACCESS_KEY_ID, MOOT_S3_SECRET_ACCESS_KEY"));
    assert!(!shown.contains("not-a-real"));
    for conflict in [("MOOT_S3_REGION", "eu-west-2"), ("MOOT_S3_SECRET_ACCESS_KEY", "not-a-real-other-key")] {
        let (code, shown, why) = config(&[conflict]);
        assert_eq!((code, shown.as_str()), (Some(2), ""));
        assert!(why.contains(conflict.0) && !why.contains("not-a-real"), "{why}");
    }
    let out = must_end(
        moot(home.path())
            .args(["serve", "--addr", "127.0.0.1:0", "--log-file", "server.log", "--data"])
            .arg(&data)
            .envs(vars)
            .env_remove("AWS_ACCESS_KEY_ID"),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(!text(out.stderr).contains(secret));
    assert!(!data.exists() && !home.path().join("server.log").exists());
}

#[tokio::test]
async fn the_demo_is_in_memory() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let env = [
        ("MOOT_DATA", data.to_str().unwrap()),
        ("MOOT_LOG_FILE", "real.log"),
        ("MOOT_DATABASE", "postgres"),
        ("MOOT_POSTGRES_URL", "not-a-real-url"),
        ("MOOT_POSTGRES_INIT", "1"),
        ("MOOT_UPLOADS", "s3"),
        ("MOOT_UPLOAD_INIT", "1"),
        ("MOOT_S3_SECRET_ACCESS_KEY_FILE", "missing"),
        ("MOOT_AZURE_SAS_TOKEN_FILE", "missing"),
        ("MOOT_AZURE_SAS_TOKEN", "not-a-real-sas"),
        ("AZURE_STORAGE_SAS_TOKEN", "not-a-real-other-sas"),
        ("MOOT_OIDC_CLIENT_SECRET_FILE", "missing"),
        ("MOOT_OIDC_ISSUER", "not-a-real-issuer"),
    ];
    let mut server = Server::start_ready(home.path(), &["--demo"], &env);
    let url = server.url();
    assert_eq!(server.line(), format!("Open {url} and pick somebody.\n"));

    let version = env!("CARGO_PKG_VERSION");
    let (code, line, stderr) = run(home.path(), &["server", "info", "--json", "--server", &url]);
    assert_eq!((code, stderr.as_str(), line.lines().count()), (Some(0), "", 1), "{line}");
    let sanne = "{\"id\":1,\"handle\":\"sanne\",\"name\":\"Sanne de Vries\",\"role\":\"owner\"}";
    let start = format!(
        "{{\"version\":\"{version}\",\"needs_setup\":false,\"open_url\":null,\"provider\":null,\"demo\":[{sanne},"
    );
    assert!(line.starts_with(&start) && line.ends_with("\"}]}\n"), "{line}");
    // Without --json the same, laid out for people. The flag may also come first.
    let (code, stdout, stderr) = run(home.path(), &["--server", &url, "server", "info"]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    let shown = [format!("version      {version}\n"), "needs setup  no\n".into(), "\n  1   sanne  ".into()];
    assert!(shown.iter().all(|part| stdout.contains(part)), "{stdout}");

    // What is of a workspace needs one, and it is the last part of the address. Nobody has signed in here.
    let (code, stdout, stderr) = run(home.path(), &["user", "list", "--server", &url]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert_eq!(stderr, format!("Say which workspace: --server {url}/<workspace>\n"));
    let (code, _, stderr) = run(home.path(), &["user", "list", "--server", &format!("{url}/stroopwafel/")]);
    assert_eq!((code, stderr), (Some(3), format!("Sign in first: moot login {url}/stroopwafel\n")));
    let with_one = run(home.path(), &["server", "info", "--json", "--server", &format!("{url}/stroopwafel")]);
    assert_eq!(with_one.1, line);

    // Every other address is the web app, or the page that says it is not in this build.
    let page = reqwest::get(format!("{url}/nothing/here")).await.unwrap();
    assert_eq!((page.status().as_u16(), &page.headers()["x-content-type-options"]), (200, &"nosniff".parse().unwrap()));
    assert!(page.text().await.unwrap().contains("<title>moot</title>"));
    assert_eq!(reqwest::get(format!("{url}/api/nothing")).await.unwrap().status(), 404);

    let (status, stdout, log) = server.end("-TERM").await;
    assert_eq!((status.code(), stdout.as_str()), (Some(0), ""), "{log}");
    for ignored in ["not-a-real", "MOOT_POSTGRES", "MOOT_OIDC", "MOOT_UPLOAD", "MOOT_S3", "AZURE"] {
        assert!(!log.contains(ignored), "{log}");
    }
    let made: Vec<_> = fs::read_dir(home.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(made, ["log"], "it wrote something");
}

/// Calls an operation as the web app does, with this cookie.
async fn post(server: &Server, op: &str, cookie: &str, body: String) -> reqwest::Response {
    let of_the_server = |(id, scope)| id == op && scope == Scope::Server;
    let all = OPS.iter().map(|op| (op.id, op.scope));
    let ours = all.chain(STEPS.iter().map(|step| (step.id, step.scope))).any(of_the_server);
    let workspace = if ours { "" } else { "/stroopwafel" };
    let request = reqwest::Client::new().post(format!("http://{}{workspace}/api/v1/{op}", server.addr())).body(body);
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
        "token": link.split_once("/setup#").unwrap().1, "workspace_name": "Stroopwafel Software",
        "workspace_address": "stroopwafel", "handle": "sanne", "name": "Sanne de Vries",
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
            (format!("http://{}/stroopwafel/api/v1/message.send", server.addr), cookie.clone(), taken.clone());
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
    // It has another port now, and the name of the cookie has the port in it.
    let port = server.addr.rsplit_once(':').unwrap().1;
    let cookie = format!("moot_session_{port}={}", cookie.split_once('=').unwrap().1);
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
    assert_eq!(post(&server, "invite.show", &ben, json!({"url": made["url"]}).to_string()).await.status(), 200);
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
    let there = format!("{}/stroopwafel", server.url());
    assert_eq!(login(home.path(), &there, &token).0, Some(0));
    assert_eq!(run(home.path(), &["send", "general", "hi"]).0, Some(0));
    for (op, cookie) in [(token.as_str(), &second), ("client.boot", &format!("moot_session={token}"))] {
        assert!(post(&server, op, cookie, "{}".into()).await.status().is_client_error());
    }
    // The same with one of the server.
    let of_server = server_token(&server, &second, "write").await;
    assert_eq!(login(home.path(), &server.url(), &of_server).0, Some(0));
    assert_eq!(run(home.path(), &["account", "show"]).0, Some(0));
    for (op, cookie) in [(of_server.as_str(), &second), ("account.show", &format!("moot_session={of_server}"))] {
        assert!(post(&server, op, cookie, "{}".into()).await.status().is_client_error());
    }
    // The two secrets of a question: of its link, and of who asked.
    let input = json!({"name": "clean-up", "may": "manage", "manage_days": 1});
    let manages: Value = post(&server, "token.create", &second, input.to_string()).await.json().await.unwrap();
    let manages = manages["secret"].as_str().unwrap().to_string();
    assert_eq!(login(home.path(), &there, &manages).0, Some(0));
    let (code, _, asked) = run(home.path(), &["invite", "create", "--json"]);
    let asked = serde_json::from_str::<Value>(&asked).unwrap()["error"].take();
    let (question, page) = (asked["question"].as_str().unwrap(), asked["open_url"].as_str().unwrap());
    let page = page.split_once("/account/allow#").unwrap().1;
    assert_eq!((code, run(home.path(), &["invite", "create", "--question", question]).0), (Some(7), Some(7)));
    for (op, input, status) in [
        ("allow.show", json!({"secret": page}), 200),
        ("allow.show", json!({"secret": question}), 410),
        ("allow.answer", json!({"secret": page, "allow": false}), 200),
        (page, json!({}), 404),
        (question, json!({}), 404),
    ] {
        assert_eq!(post(&server, op, &second, input.to_string()).await.status(), status, "{op}");
    }
    // The address of an incoming webhook: used, and sent as what it is not.
    let hook = |input: Value| {
        let (server, second) = (&server, &second);
        async move {
            let made: Value = post(server, "webhook.create", second, input.to_string()).await.json().await.unwrap();
            made["post_url"].as_str().map(str::to_string)
        }
    };
    let hook_url = hook(json!({"kind": "incoming", "name": "Build bot", "channel": "general"})).await.unwrap();
    let into = hook_url.rsplit_once('/').unwrap().1;
    let built = |to: String| reqwest::Client::new().post(to).body("{\"text\": \"built\"}").send();
    let hooks = format!("http://{}/stroopwafel/hooks", server.addr);
    assert_eq!(built(format!("{hooks}/{into}")).await.unwrap().status(), 200);
    assert_eq!(built(format!("{hooks}/{into}/more")).await.unwrap().status(), 405);
    assert_eq!(post(&server, into, &second, "{}".into()).await.status(), 404);
    // That of an outgoing one can have a key in it. The database has it, the log says only that nobody answered there.
    let key = "a-key-of-the-receiver";
    assert_eq!(
        hook(json!({"kind": "outgoing", "url": format!("http://{key}:{key}@127.0.0.1:1/{key}?{key}={key}")})).await,
        None
    );
    assert_eq!(built(format!("{hooks}/{into}")).await.unwrap().status(), 200);
    // Something for the log: databases that lost a column.
    let workspace = Store::open(&data.join("workspaces/1/moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let start = Instant::now();
    while !fs::read_to_string(&server.log).unwrap().contains("WARN  hook.failed ") {
        assert!(start.elapsed() < Duration::from_secs(10), "the log says nothing of the outgoing webhook");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The addresses that take and give a file: used, sent as what they are not, and with a database that is broken.
    let made = async |op: &str, input: Value, field: &str| {
        let made: Value = post(&server, op, &second, input.to_string()).await.json().await.unwrap();
        made[field].as_str().unwrap_or_else(|| panic!("{made}")).to_string()
    };
    let bytes = |to: &str| reqwest::Client::new().post(to).body("the plan").send();
    let up = made("file.upload", json!({"name": "plan.txt"}), "upload_url").await;
    let file: Value = bytes(&up).await.unwrap().json().await.unwrap();
    assert_eq!(bytes(&up).await.unwrap().status(), 410);
    let open_up = made("file.upload", json!({"name": "plan.txt"}), "upload_url").await;
    let down = made("file.download", json!({"file_id": file["id"]}), "download_url").await;
    assert_eq!(reqwest::get(&down).await.unwrap().text().await.unwrap(), "the plan");
    let key_of = |url: &str| url.split_once("?key=").unwrap().1.to_string();
    let (up, open_up, down) = ((key_of(&up), up), (key_of(&open_up), open_up), (key_of(&down), down));
    for (key, _) in [&up, &open_up, &down] {
        assert_eq!(post(&server, key, &second, "{}".into()).await.status(), 404);
    }
    workspace.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE files RENAME COLUMN name TO x")?)).await.unwrap();
    assert_eq!(bytes(&open_up.1).await.unwrap().status(), 500);
    assert_eq!(reqwest::get(&down.1).await.unwrap().status(), 500);
    workspace.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE webhooks RENAME COLUMN hash TO x")?)).await.unwrap();
    assert_eq!(built(format!("{hooks}/{into}")).await.unwrap().status(), 500);
    drop(workspace);
    let store = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE accounts RENAME COLUMN server_admin TO x")?)).await.unwrap();
    assert_eq!(post(&server, "account.show", &second, "{}".into()).await.status(), 500);

    let setup = link.split_once('#').unwrap().1;
    let passkey = "what a passkey says";
    let (up, open_up, down) = (up.0.as_str(), open_up.0.as_str(), down.0.as_str());
    let of_links = [setup, invite, sign_in_link, link_used, attempt, passkey, &token, into, wrong, "a broken token"];
    let secrets = [&of_links[..], &[&manages, &of_server, question, page, up, open_up, down]].concat();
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
    let all = all.into_iter().map(|(name, bytes)| (name, bytes, "Sanne de Vries"));
    for (name, bytes, known) in all.chain([("the log".to_string(), log.into(), "cause=\"no such column\"")]) {
        let has = |what: &str| bytes.windows(what.len()).any(|part| part == what.as_bytes());
        assert!(has(known), "{name} has no {known:?}");
        for secret in secrets.iter().chain(&cookies) {
            assert!(!has(secret), "{name} has {secret:?}");
        }
    }
}

/// Runs a command with this on stdin.
fn run_with(home: &Path, args: &[&str], stdin: &str) -> (Option<i32>, String, String) {
    with_input(moot(home).args(args), stdin)
}

fn with_input(moot: &mut Command, stdin: &str) -> (Option<i32>, String, String) {
    let moot = moot.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = moot.spawn().unwrap();
    // One that ends before it reads has closed it.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let out = child.wait_with_output().unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

/// Runs a command at a terminal, where somebody types this once it asks: how it ended, and all that the terminal shows. `script` makes the
/// terminal; macOS and Linux each have their own.
fn at_a_terminal(home: &Path, args: &[&str], answer: &str) -> (Option<i32>, String) {
    at_a_terminal_while(home, args, answer, || ())
}

/// The same, with something that happens while the question stands there.
fn at_a_terminal_while(home: &Path, args: &[&str], answer: &str, meanwhile: impl Fn()) -> (Option<i32>, String) {
    at_a_terminal_when(home, args, "[y/N] ", answer, |_| meanwhile())
}

/// Runs `moot serve` at a terminal until it says this, and then somebody presses Ctrl+C.
fn serve_at_a_terminal(home: &Path, args: &[&str], env: &[(&str, &str)], until: &str) -> String {
    let args = [&["serve", "--addr", "127.0.0.1:0"], args].concat();
    let (code, shown) = in_a_terminal(home, &args, env, until, "\x03", |_| ());
    assert_eq!(code, Some(0), "{shown}");
    shown
}

/// The same for another question, which ends with this. What stands there goes along.
fn at_a_terminal_when(
    home: &Path,
    args: &[&str],
    question: &str,
    answer: &str,
    meanwhile: impl Fn(&str),
) -> (Option<i32>, String) {
    in_a_terminal(home, args, &[], question, answer, meanwhile)
}

fn in_a_terminal(
    home: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    question: &str,
    answer: &str,
    meanwhile: impl Fn(&str),
) -> (Option<i32>, String) {
    let program = env!("CARGO_BIN_EXE_moot");
    let mut script = Command::new("/usr/bin/script");
    if cfg!(target_os = "macos") {
        script.args(["-q", "/dev/null", program]).args(args);
    } else {
        let quoted: Vec<_> = [program].iter().chain(args).map(|arg| format!("'{arg}'")).collect();
        // Replace the shell: otherwise Ctrl+C can make it report 130 even when moot exits cleanly.
        script.args(["-qec", &format!("exec {}", quoted.join(" ")), "/dev/null"]);
    }
    script.env_clear().env("HOME", home).env("XDG_CONFIG_HOME", home.join(".config")).current_dir(home);
    script.envs(env.iter().copied());
    let mut child = script.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut stdin, mut stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let (mut shown, mut byte) = (Vec::new(), [0]);
    let mut typed = false;
    while stdout.read(&mut byte).unwrap() > 0 {
        shown.push(byte[0]);
        if !typed && shown.ends_with(question.as_bytes()) {
            meanwhile(&text(shown.clone()));
            stdin.write_all(answer.as_bytes()).unwrap();
            typed = true;
        }
    }
    drop(stdin);
    (child.wait().unwrap().code(), text(shown).replace('\r', "").replace("^D\u{8}\u{8}", ""))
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

/// The same for the server, as `/account/tokens` makes it.
async fn server_token(server: &Server, cookie: &str, may: &str) -> String {
    let made = post(server, "account.create_token", cookie, json!({"name": "laptop", "may": may}).to_string()).await;
    let made: Value = made.json().await.unwrap();
    made["secret"].as_str().unwrap_or_else(|| panic!("{made}")).to_string()
}

/// A server with the workspace Stroopwafel Software, where Sanne is signed in on the command line: also her cookie, and the address.
async fn signed_in(home: &Path) -> (Server, String, String) {
    let data = home.join("data");
    let server = Server::start(home, &["--data", data.to_str().unwrap()], &[("MOOT_TEST_LIMITS", "off")]);
    let res = open_setup_link(&server, &server.setup_link.clone().unwrap()).await;
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let there = format!("{}/stroopwafel", server.url());
    let (code, stdout, stderr) = login(home, &there, &token(&server, &cookie).await);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    let signed_in = "Signed in to Stroopwafel Software as @sanne. Commands go there when you do not say --server.";
    let make = format!(
        "Make an access token at {there}/settings/tokens, and for a bot at {there}/settings/bots. Paste it here."
    );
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
    assert_eq!(login(home, &format!("{url}/Stroopwafel/"), &second).0, Some(0));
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
    let nowhere = format!("This is a token of a workspace. Say which: moot login {url}/<workspace>\n");
    let (code, _, stderr) = login(home, &url, &second);
    assert!(code == Some(2) && stderr.ends_with(&nowhere), "{stderr}");
    let nowhere = "Say which workspace: moot login http://localhost:8484/<workspace>\n".to_string();
    assert_eq!(run(home, &["login"]), (Some(2), String::new(), nowhere));
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);

    // Words that are typed, and words from stdin.
    let sent = ok(&["send", "general", "Version 2.4 is live."], "");
    assert!(sent.contains("@sanne") && sent.contains("Version 2.4 is live."), "{sent}");
    ok(&["send", "#general", "-"], "one\ntwo  – “three”\n");
    ok(&["message", "send", "general", "-"], "from the long form");
    let sent: Value = serde_json::from_str(&ok(&["send", "general", "--json", "wrogn"], "")).unwrap();
    ok(&["message", "edit", &sent["id"].to_string(), "-"], "wrong");
    let log: Value = serde_json::from_str(&ok(&["read", "general", "--json"], "")).unwrap();
    let texts: Vec<_> = log["items"].as_array().unwrap().iter().map(|one| one["text"].as_str().unwrap()).collect();
    assert_eq!(
        texts[texts.len() - 4..],
        ["Version 2.4 is live.", "one\ntwo  – “three”", "from the long form", "wrong"]
    );

    // To a person: it opens the direct message.
    let invite: Value = post(&server, "invite.create", &cookie, "{}".into()).await.json().await.unwrap();
    let invite = invite["url"].as_str().unwrap().split_once("/invite#").unwrap().1;
    let ben = come_in(&server, "invite", json!({"token": invite, "handle": "ben", "name": "Ben Okafor"})).await;
    assert_eq!(ben.status(), 200);
    ok(&["send", "@ben", "hi"], "");
    let channels = ok(&["channels"], "");
    assert!(channels.contains("#general") && channels.contains("  @ben "), "{channels}");
    assert!(ok(&["read", "general"], "").lines().all(|line| !line.ends_with("  hi")), "it went to the channel");
    assert!(ok(&["read", "@ben"], "").trim_end().ends_with("  hi"));
    assert!(ok(&["message", "search", "hi", "--channel", "@ben", "--from", "1h"], "").trim_end().ends_with("  hi"));
    let nobody = run(home, &["send", "@nobody", "hi"]);
    assert_eq!((nobody.0, nobody.2.as_str()), (Some(4), "That person doesn’t exist.\n"));

    // The login is for that workspace only: also the same server under another name gets no token.
    for other in [format!("{url}/other"), format!("http://{}/stroopwafel", server.addr)] {
        let (code, _, stderr) = run(home, &["channels", "--server", &other]);
        assert_eq!((code, stderr), (Some(3), format!("Sign in first: moot login {other}\n")));
    }
    ok(&["channels", "--server", &there], "");
    // `server info` goes there too.
    assert!(ok(&["server", "info"], "").contains(env!("CARGO_PKG_VERSION")));

    // Revoked, it says how to go on.
    let list: Value = serde_json::from_str(&ok(&["token", "list", "--json"], "")).unwrap();
    let revoke = json!({"token_id": list["items"][1]["id"], "sure": true}).to_string();
    assert_eq!(post(&server, "token.revoke", &cookie, revoke).await.status(), 200);
    let (code, _, stderr) = run(home, &["read", "general"]);
    let again = format!("Your token does not work any more. Sign in again: moot login {there}\n");
    assert_eq!((code, stderr), (Some(3), again));

    // A file that somebody broke is not silently somebody who never signed in.
    fs::write(&file, "{").unwrap();
    let (code, _, stderr) = run(home, &["channels"]);
    assert!(code == Some(1) && stderr.starts_with(&format!("Cannot read {}: ", file.display())), "{stderr}");
}

/// The address of a login, and all that `moot whoami --json` says of it.
fn known(address: &str, handle: &str, name: &str, may: &str) -> Value {
    json!({"address": address, "handle": handle, "name": name, "may": may, "manage_until": null, "problem": null})
}

/// The server from another computer, beside a login of a workspace: contract.md, section 1, "Commands of the server".
#[tokio::test]
async fn login_to_the_server() {
    let (home, laptop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (home, laptop) = (home.path(), laptop.path());
    let (server, cookie, there) = signed_in(home).await;
    let url = server.url();
    let ok = |at: &Path, args: &[&str]| {
        let (code, stdout, stderr) = run(at, args);
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        stdout + &stderr
    };
    let file = |at: &Path| fs::read_to_string(at.join(".config/moot/logins.json")).unwrap_or_default();

    // Each command of the server says what is missing, and nothing of a link.
    let made: Value = post(&server, "invite.create", &cookie, "{}".into()).await.json().await.unwrap();
    let link = made["url"].as_str().unwrap();
    let first = (Some(3), String::new(), format!("Sign in to the server first: moot login {url}\n"));
    let commands: &[&[&str]] = &[
        &["workspace", "list"],
        &["workspace", "create", "Studio", "studio"],
        &["account", "show"],
        &["account", "list"],
        &["passkey", "list"],
        &["provider", "disconnect"],
        &["auth", "list-sessions"],
        &["invite", "join", link],
    ];
    for command in commands {
        assert_eq!(run(home, command), first, "{command:?}");
    }

    // A token of the other kind goes nowhere: here nobody would answer.
    let secret = server_token(&server, &cookie, "manage").await;
    let of_workspace = token(&server, &cookie).await;
    let nobody = "http://127.0.0.1:1";
    for (address, wrong, says) in [
        (
            nobody.to_string(),
            &of_workspace,
            format!("This is a token of a workspace. Say which: moot login {nobody}/<workspace>"),
        ),
        (
            format!("{nobody}/stroopwafel"),
            &secret,
            format!("This is a token of the server. Sign in to that: moot login {nobody}"),
        ),
    ] {
        let (code, _, stderr) = login(home, &address, wrong);
        assert_eq!((code, stderr.lines().last()), (Some(2), Some(says.as_str())));
    }
    let (code, _, stderr) = login(home, &url, "moot_server_not-a-real-token");
    assert!(code == Some(3) && stderr.contains(&format!("This token does not work at {url}. ")), "{stderr}");
    assert!(!file(home).contains("moot_server_"));

    // Beside the one of the workspace, which stays the last.
    let (code, stdout, stderr) = login(home, &url, &secret);
    let said = format!(
        "Make an access token at {url}/account/tokens. Paste it here.\nSigned in to the server {url} as @sanne. Commands of the \
         server go there when you do not say --server.\n"
    );
    assert_eq!((code, stdout.as_str(), stderr), (Some(0), "", said));
    ok(home, &["send", "general", "hi"]);
    for command in [
        &["workspace", "list"][..],
        &["workspace", "create", "Studio", "studio"],
        &["account", "show"],
        &["account", "list-tokens"],
        &["passkey", "list"],
        &["auth", "list-sessions"],
        &["invite", "show", link],
        &["invite", "join", link],
    ] {
        ok(home, command);
    }
    // The other one is of nobody who is signed in here.
    let elsewhere = run(home, &["account", "show", "--server", nobody]);
    assert_eq!((elsewhere.0, elsewhere.2), (Some(3), format!("Sign in to the server first: moot login {nobody}\n")));
    // What a person has to say yes to.
    for command in [&["account", "sign-in-link"][..], &["passkey", "create"]] {
        let (code, _, stderr) = run(home, command);
        assert!(code == Some(7) && stderr.contains(&format!("{url}/account/allow#")), "{command:?}: {stderr}");
    }
    let mine = |all: &str| serde_json::from_str::<Value>(all).unwrap();
    let who = mine(&ok(home, &["whoami", "--json"]));
    assert_eq!(who["current"], known(&there, "sanne", "Sanne de Vries", "write"));
    let other = &who["others"][0];
    assert_eq!(
        (&other["address"], &other["may"], who["others"].as_array().unwrap().len()),
        (&json!(url), &json!("manage"), 1)
    );
    assert!(other["manage_until"].is_i64());
    let shown = ok(home, &["whoami"]);
    let begins = format!(
        "@sanne, Sanne de Vries, may write\nCommands go to {there}\nCommands of the server go to {url}\n\n\
         Your other logins:\n{url}  @sanne, Sanne de Vries, may manage until "
    );
    assert!(shown.starts_with(&begins), "{shown}");
    // Somebody else's moot, whose server does not answer, is in its own line, and with `--server` that one comes first.
    let shown = ok(home, &["whoami", "--server", &url]);
    assert!(
        shown.contains(&format!("Commands go to {url}\n\nYour other logins:\n"))
            && shown.contains(&format!("\n{there}  @sanne")),
        "{shown}"
    );

    // On another computer, where nobody is signed in to anything: there it is the last login.
    let read = server_token(&server, &cookie, "read").await;
    let (code, _, stderr) = login(laptop, &url, &read);
    let which = "as @sanne. Commands go there when you do not say --server.\n";
    assert!(code == Some(0) && stderr.ends_with(which), "{stderr}");
    ok(laptop, &["account", "show"]);
    let (code, _, stderr) = run(laptop, &["account", "update", "--handle", "sanne2"]);
    assert!(code == Some(3) && stderr.contains(&format!("{url}/account/tokens")), "{stderr}");
    let which = format!("Say which workspace: --server {url}/<workspace>\n");
    assert_eq!(run(laptop, &["channels"]), (Some(2), String::new(), which));
    assert_eq!(
        mine(&ok(laptop, &["whoami", "--json"])),
        json!({"current": known(&url, "sanne", "Sanne de Vries", "read"), "others": []})
    );

    // It ends there and here, and no other token does.
    assert_eq!(ok(laptop, &["logout"]), format!("Signed out of {url}.\n"));
    assert!(!file(laptop).contains("moot_"));
    assert_eq!(run(laptop, &["logout"]), (Some(3), String::new(), "You are not signed in anywhere.\n".into()));
    assert_eq!(run(laptop, &["whoami"]).0, Some(3));
    let not_here = format!("You are not signed in to {url}.\n");
    assert_eq!(run(laptop, &["logout", &url]), (Some(3), String::new(), not_here));
    assert_eq!(login(laptop, &url, &read).0, Some(3), "it still works at the server");
    assert_eq!(mine(&ok(home, &["account", "list-tokens", "--json"]))["items"].as_array().unwrap().len(), 1);

    // That of the workspace is the last one: after it nothing takes its place.
    let kept: Value = mine(&file(home));
    let of_workspace = kept["logins"][&there].as_str().unwrap().to_string();
    let still = format!("Signed out of {there}. Your other logins are still there: say which with --server.\n");
    assert_eq!(ok(home, &["logout"]), still);
    assert_eq!(login(home, &there, &of_workspace).0, Some(3), "it still works at the server");
    assert_eq!(run(home, &["channels"]).0, Some(3));
    assert_eq!(run(home, &["logout"]), (Some(2), String::new(), format!("Say where: moot logout {url}\n")));
    let who = mine(&ok(home, &["whoami", "--json"]));
    assert_eq!((&who["current"], &who["others"][0]["address"]), (&Value::Null, &json!(url)));
    // A command of the server says where it can go, and nobody makes another token for nothing.
    let which = (Some(2), String::new(), format!("Say which server: --server {url}\n"));
    assert_eq!(run(home, &["account", "show"]), which);
    let none = "Sign in first: moot login https://chat.example.com/stroopwafel, with the address of your workspace.\n";
    assert_eq!(run(home, &["channels"]), (Some(3), String::new(), none.into()));
    ok(home, &["account", "show", "--server", &url]);

    // Revoked in the browser: `whoami` says so, and to sign out is no error.
    let id = mine(&ok(home, &["account", "list-tokens", "--json", "--server", &url]))["items"][0]["id"].take();
    let revoke = json!({"token_id": id, "sure": true}).to_string();
    assert_eq!(post(&server, "account.revoke_token", &cookie, revoke).await.status(), 200);
    let ended = format!("Your token does not work any more. Sign in again: moot login {url}");
    assert_eq!(mine(&ok(home, &["whoami", "--json"]))["others"][0]["problem"], json!(ended));
    assert_eq!(ok(home, &["logout", &url]), format!("Signed out of {url}.\n"));

    // The server is away: it is forgotten here all the same, and somebody hears where the rest is done.
    let last = server_token(&server, &cookie, "write").await;
    assert_eq!(login(home, &url, &last).0, Some(0));
    assert_eq!(login(home, &there, &token(&server, &cookie).await).0, Some(0));
    server.end("-TERM").await;
    let who = mine(&ok(home, &["whoami", "--json"]));
    for one in [&who["current"], &who["others"][0]] {
        assert!(one["problem"].as_str().unwrap().starts_with("Can’t reach moot at "), "{one}");
    }
    for (address, page) in [(&url, format!("{url}/account/tokens")), (&there, format!("{there}/settings/tokens"))] {
        let said = format!("moot forgot it here. It could not end it there: revoke it at {page}\n");
        assert_eq!(run(home, &["logout", address]), (Some(0), String::new(), said));
        assert!(!file(home).contains(&format!("\"{address}\"")));
    }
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
        let mut watch = moot(home);
        watch.arg("watch").args(args);
        Self::of(watch, "sanne")
    }

    fn of(mut watch: Command, who: &str) -> Self {
        let mut child = watch.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        fn lines(from: impl Read + Send + 'static) -> mpsc::Receiver<String> {
            let (to, lines) = mpsc::channel();
            thread::spawn(move || {
                BufReader::new(from).lines().map_while(Result::ok).try_for_each(|line| to.send(line))
            });
            lines
        }
        let (events, notes) = (lines(child.stdout.take().unwrap()), lines(child.stderr.take().unwrap()));
        let watch = Self { child, events, notes };
        assert_eq!(watch.note(), format!("Watching Stroopwafel Software as @{who}. Ctrl+C stops it."));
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

/// contract.md, section 1, "On the command line": the server says `max_uses`, and here that is typed as `--max-uses`.
#[tokio::test]
async fn a_wrong_number() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, there) = signed_in(home).await;
    let input = json!({"name": "manages", "may": "manage"}).to_string();
    let made: Value = post(&server, "token.create", &cookie, input).await.json().await.unwrap();
    assert_eq!(login(home, &there, made["secret"].as_str().unwrap()).0, Some(0));
    for (args, says) in [
        (&["invite", "create", "--max-uses", "0"][..], "--max-uses is 1 to 100.\n"),
        (&["message", "list", "general", "--limit", "0"], "--limit is 1 or more.\n"),
        (
            &["message", "list", "general", "--before", "x"],
            "Invalid value 'x' for '--before <message-id>': that is no whole number. moot message list --help shows how.\n",
        ),
    ] {
        assert_eq!(run(home, args), (Some(2), String::new(), says.into()));
    }
}

/// What destroys something shows what it hits, and asks the person at a terminal. A program hears it, and does it with `--sure`.
#[tokio::test]
async fn asks_first() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, _) = signed_in(home).await;
    let sent = async || {
        let input = json!({"channel": "general", "text": "The new” rack\nis in."});
        let sent: Value = post(&server, "message.send", &cookie, input.to_string()).await.json().await.unwrap();
        sent["id"].to_string()
    };
    let is_there = |id: &str| run(home, &["message", "show", id]).0 == Some(0);
    // The day is that of the test.
    let below = |shown: &str| {
        let line =
            shown.lines().find(|line| line.starts_with("@sanne in #general, ")).unwrap_or_else(|| panic!("{shown}"));
        assert!(line.ends_with(": “The new' rack is in.”"), "{line}");
        assert!(shown.contains("\nIn Stroopwafel Software.\n"), "{shown}");
    };

    // Whoever is no terminal is not asked, and nothing is guessed.
    let id = sent().await;
    let (code, stdout, stderr) = run_with(home, &["message", "delete", &id], "y\n");
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    let says = "Delete a message for everyone? Nothing happened yet. Add --sure when you mean it.\n";
    assert!(stderr.starts_with(says), "{stderr}");
    below(&stderr);
    let (code, _, stderr) = run(home, &["message", "delete", &id, "--json"]);
    let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
    assert_eq!(
        (code, &error["field"], &error["about"]["workspace"]),
        (Some(2), &json!("sure"), &json!("Stroopwafel Software"))
    );
    assert!(is_there(&id));

    // No is what somebody says who only presses Enter.
    for answer in ["n\n", "\n", "yess\n"] {
        let (code, shown) = at_a_terminal(home, &["message", "delete", &id], answer);
        assert!(shown.starts_with("Delete a message for everyone?\n"), "{shown}");
        below(&shown);
        assert!(shown.contains("Go on? [y/N] ") && shown.ends_with("Nothing happened.\n"), "{shown}");
        assert_eq!(code, Some(2));
        assert!(is_there(&id));
    }
    let (code, shown) = at_a_terminal(home, &["message", "delete", &id], "y\n");
    assert_eq!(code, Some(0), "{shown}");
    assert!(!is_there(&id));
    // With JSON it is a program, wherever it runs.
    let id = sent().await;
    let (code, shown) = at_a_terminal(home, &["message", "delete", &id, "--json"], "y\n");
    assert!(code == Some(2) && !shown.contains("Go on?"), "{shown}");
    assert_eq!(run(home, &["message", "delete", &id, "--sure"]).0, Some(0));
    assert!(!is_there(&id));

    // The last one in a private channel.
    let made = json!({"name": "money", "kind": "private"}).to_string();
    post(&server, "channel.create", &cookie, made).await;
    let (code, shown) = at_a_terminal(home, &["channel", "leave", "money"], "n\n");
    let line = "Leave a channel?\n#money. Nobody else is in it. Once you leave, nobody can read it any more.\nIn Stroopwafel Software.\n";
    assert!(code == Some(2) && shown.starts_with(line), "{shown}");

    // Yes is to what was shown, whoever has the name by then.
    for name in ["old-notes", "website"] {
        assert_eq!(run(home, &["channel", "create", name]).0, Some(0));
    }
    let (code, shown) = at_a_terminal_while(home, &["channel", "archive", "old-notes"], "y\n", || {
        for (from, to) in [("old-notes", "old-notes-2"), ("website", "old-notes")] {
            assert_eq!(run(home, &["channel", "update", from, "--name", to]).0, Some(0));
        }
    });
    assert_eq!(code, Some(0), "{shown}");
    let is_archived = |name: &str| {
        let shown: Value = serde_json::from_str(&run(home, &["channel", "show", name, "--json"]).1).unwrap();
        !shown["archived_at"].is_null()
    };
    assert_eq!((is_archived("old-notes-2"), is_archived("old-notes")), (true, false));

    // The workspace, and never the log, says what a token did.
    let input = json!({"name": "clean-up", "may": "manage", "manage_days": 1});
    let token: Value = post(&server, "token.create", &cookie, input.to_string()).await.json().await.unwrap();
    login(home, &format!("{}/stroopwafel", server.url()), token["secret"].as_str().unwrap());
    assert_eq!(run(home, &["channel", "archive", "money", "--sure"]).0, Some(0));
    // The name of a private channel is no more for the log than a text is.
    assert_eq!(run(home, &["channel", "unarchive", "money"]).0, Some(0));
    assert_eq!(run(home, &["user", "create-bot", "stock-bot", "Stock Bot"]).0, Some(0));
    assert_eq!(run(home, &["webhook", "list"]).0, Some(0));
    let log = fs::read_to_string(&server.log).unwrap();
    assert_eq!(actions(&log), [SET_UP]);
    let (code, shown, _) = run(home, &["workspace", "list-actions", "--user", "sanne"]);
    assert_eq!(code, Some(0));
    assert!(shown.contains("created the bot “Stock Bot”, with the token “clean-up”"), "{shown}");
    assert!(!shown.contains("rack") && !shown.contains("deleted a message"));
    assert!(
        !log.contains("rack") && !log.contains("Stock Bot") && !log.contains("money") && !log.contains("moot_"),
        "{log}"
    );
}

/// A key that may manage one workspace keeps nobody from seeing what is done elsewhere, or with itself.
#[tokio::test]
async fn a_busy_token_hides_nothing() {
    let home = tempfile::tempdir().unwrap();
    let (server, cookie, there) = signed_in(home.path()).await;
    let input = json!({"name": "clean-up", "may": "manage", "manage_days": 1});
    let token: Value = post(&server, "token.create", &cookie, input.to_string()).await.json().await.unwrap();
    let (client, times) = (reqwest::Client::new(), 100);
    for (op, input) in [("webhook.list", json!({})), ("workspace.update", json!({"name": "Stroopwafel Software"}))] {
        for _ in 0..times {
            let call = client.post(format!("{there}/api/v1/{op}")).bearer_auth(token["secret"].as_str().unwrap());
            assert_eq!(call.json(&input).send().await.unwrap().status(), 200, "{op}");
        }
    }
    let input = json!({"name": "Night Shop", "address": "night-shop"}).to_string();
    assert_eq!(post(&server, "workspace.create", &cookie, input).await.status(), 200);
    assert_eq!(post(&server, "account.sign_in_link", &cookie, "{}".into()).await.status(), 200);
    let (_, _, log) = server.end("-TERM").await;
    assert_eq!(actions(&log), [SET_UP, "op=workspace.create by=1 on=workspace id=2 via=web"]);
}

/// What an action was done to, where the number in the answer is of something else, or where two are named.
#[tokio::test]
async fn what_an_action_was_done_to() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, there) = signed_in(home).await;
    let made = async |op: &str, input: Value| -> Value {
        post(&server, op, &cookie, input.to_string()).await.json().await.unwrap()
    };
    made("user.create_bot", json!({"handle": "stock-bot", "name": "Stock Bot"})).await;
    made("channel.create", json!({"name": "website"})).await;
    for op in ["add-member", "remove-member"] {
        let (code, _, stderr) = run(home, &["channel", op, "website", "stock-bot", "--sure", "--server", &there]);
        assert_eq!(code, Some(0), "{stderr}");
    }
    made("invite.create", json!({})).await;
    let link = made("invite.create", json!({})).await;
    let secret = server_token(&server, &cookie, "manage").await;
    assert_eq!(login(home, &server.url(), &secret).0, Some(0));
    let (code, _, stderr) = run(home, &["invite", "join", link["url"].as_str().unwrap()]);
    assert_eq!(code, Some(0), "{stderr}");
    let log = fs::read_to_string(&server.log).unwrap();
    assert_eq!(actions(&log), [SET_UP]);
    let list = made("workspace.list_actions", json!({})).await;
    let action = &list["items"][2];
    assert_eq!(action["op"], "channel.remove_member");
    assert_eq!(action["target_id"], 2);
    assert_eq!(action["channel_id"], 2);
    assert!(action["sentence"].as_str().unwrap().contains("out of #website"));
    let (code, shown, _) = run(home, &["server", "list-actions"]);
    assert_eq!(code, Some(0));
    assert!(shown.contains("made a setup link") && shown.contains("set up this server"), "{shown}");
}

/// Also what fails before it is known who asks, or in what is no operation.
#[tokio::test]
async fn a_failure_says_where() {
    let home = tempfile::tempdir().unwrap();
    let (server, cookie, there) = signed_in(home.path()).await;
    let made = async |op: &str, input: Value| -> Value {
        post(&server, op, &cookie, input.to_string()).await.json().await.unwrap()
    };
    let token = token(&server, &cookie).await;
    let hook = made("webhook.create", json!({"kind": "incoming", "name": "Build", "channel": "general"})).await;
    let up = made("file.upload", json!({"name": "plan.txt"})).await;
    let client = reqwest::Client::new();
    let fails = async |to: &str, body: Option<&'static str>, token: Option<&str>| {
        let call = match body {
            Some(body) => client.post(to).body(body),
            None => client.get(to),
        };
        let call = if let Some(token) = token { call.bearer_auth(token) } else { call };
        let call =
            call.header("content-type", "application/json").header("accept", "application/json, text/event-stream");
        let res = call.send().await.unwrap();
        assert_eq!(res.status(), 500, "{to}");
    };
    let data = home.path().join("data");
    let files = data.join("workspaces/1/files");
    fs::create_dir_all(&files).unwrap();
    let mode = |mode| fs::set_permissions(&files, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    fails(&format!("{there}/api/v1/files?name=plan.txt"), Some("the plan"), Some(&token)).await;
    fails(up["upload_url"].as_str().unwrap(), Some("the plan"), None).await;
    mode(0o700);

    let workspace = Store::open(&data.join("workspaces/1/moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let broken = "ALTER TABLE tokens RENAME COLUMN hash TO x; ALTER TABLE webhooks RENAME COLUMN hash TO x";
    workspace.write(move |tx, _| Ok(tx.execute_batch(broken)?)).await.unwrap();
    drop(workspace);
    fails(&format!("{there}/api/v1/channel.list"), Some("{}"), Some(&token)).await;
    fails(&format!("{there}/files/1/plan.txt"), None, Some(&token)).await;
    fails(&format!("{there}/mcp"), Some("{}"), Some(&token)).await;
    fails(hook["post_url"].as_str().unwrap(), Some("{}"), None).await;
    let accounts = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    let broken = "ALTER TABLE accounts RENAME COLUMN server_admin TO x";
    accounts.write(move |tx, _| Ok(tx.execute_batch(broken)?)).await.unwrap();
    drop(accounts);
    assert_eq!(post(&server, "account.show", &cookie, "{}".into()).await.status(), 500);

    let (_, _, log) = server.end("-TERM").await;
    let failed = log.lines().filter_map(|line| line.split_once(" http.failed ")?.1.split_once(" op="));
    let places: Vec<_> = failed.map(|(_, place)| numberless(place)).collect();
    let all = [
        "file.upload workspace=1 via=api user=1",
        "file.upload workspace=1 via=api user=1",
        "channel.list workspace=1 via=api",
        "file.download workspace=1 via=api",
        "/{workspace}/mcp workspace=1 via=mcp",
        "/{workspace}/hooks/{token} workspace=1 via=hook",
        "account.show via=web",
    ];
    assert_eq!(places, all, "{log}");
}

/// Writes in `#general`.
async fn say(server: &Server, cookie: &str, text: &str) {
    let res = post(server, "message.send", cookie, json!({"channel": "general", "text": text}).to_string()).await;
    assert_eq!(res.status(), 200);
}

/// What gives power is not done by a token: somebody says yes to it in the browser, and the command goes on by itself. `signing_in.rs` has
/// the rest of it.
#[tokio::test]
async fn asks_a_person() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, there) = signed_in(home).await;
    let at = |op: &'static str, cookie: String, input: Value| {
        let server = &server;
        async move { post(server, op, &cookie, input.to_string()).await }
    };
    let new_cookie =
        |res: &reqwest::Response| res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let start: Value = at("passkey.start", cookie.clone(), json!({})).await.json().await.unwrap();
    let (key, credential) = passkey::Passkey::make(&start, &server.url());
    let made = at("passkey.finish", cookie, json!({"attempt": start["attempt"], "credential": credential})).await;
    let cookie = std::sync::Mutex::new(new_cookie(&made));
    let mine = || cookie.lock().unwrap().clone();
    let input = json!({"name": "laptop", "may": "manage", "manage_days": 1});
    let token: Value = at("token.create", mine(), input).await.json().await.unwrap();
    let token = token["secret"].as_str().unwrap();
    assert_eq!(login(home, &there, token).0, Some(0));

    /// What stands behind this in what was printed.
    fn behind<'a>(shown: &'a str, text: &str) -> &'a str {
        shown.lines().find_map(|line| line.split_once(text)).unwrap_or_else(|| panic!("{shown}")).1.trim()
    }
    // Sanne opens the link that stands there, and presses Allow or No.
    let answers = async |shown: &str, allow: bool| {
        let link = behind(shown, "Say yes in the browser: ");
        let secret = link.strip_prefix(&format!("{}/account/allow#", server.url())).unwrap();
        let page: Value = at("allow.show", mine(), json!({"secret": secret})).await.json().await.unwrap();
        assert_eq!((&page["asked_how"], &page["asked_with"]["name"]), (&json!("cli"), &json!("laptop")));
        let mut input = json!({"secret": secret, "allow": allow});
        if allow {
            input["attempt"] = page["start"]["attempt"].clone();
            input["credential"] = key.show(&page["start"], &server.url());
        }
        let done = at("allow.answer", mine(), input).await;
        assert_eq!(done.status(), 200);
        if allow {
            *cookie.lock().unwrap() = new_cookie(&done);
        }
    };

    // Without a terminal it says where, and how it goes on.
    let args = ["token", "create", "nightly report", "--may", "read"];
    let (code, stdout, stderr) = run(home, &args);
    assert_eq!((code, stdout.as_str()), (Some(7), ""), "{stderr}");
    let about = "Create an access token?\n“nightly report”, for @sanne, may read\nIn Stroopwafel Software.\nSay yes in the browser: ";
    assert!(stderr.starts_with(about), "{stderr}");
    let same = behind(&stderr, "Then run this: ");
    let question = same.strip_prefix("moot token create 'nightly report' --may read --question ").unwrap();
    let with = [&args[..], &["--question", question]].concat();
    let (code, _, again) = run(home, &with);
    assert_eq!((code, again.as_str()), (Some(7), stderr.as_str()), "nobody answered yet, and it is the same link");
    answers(&stderr, true).await;
    let made: Vec<_> = (0..2).map(|_| run(home, &[&with[..], &["--json"]].concat())).collect();
    assert_eq!(made[0], made[1], "an answer can get lost on the way");
    let secret = serde_json::from_str::<Value>(&made[0].1).unwrap()["secret"].take();
    let secret = secret.as_str().unwrap();
    assert!(secret.starts_with("moot_"));
    // A program gets it as data.
    let (code, _, stderr) = run(home, &["invite", "create", "--json"]);
    let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
    assert_eq!((code, &error["code"], &error["retryable"]), (Some(7), &json!("needs_person"), &json!(false)));
    assert!(error["open_url"].is_string() && error["question"].is_string() && error["expires_at"].is_i64());

    // At a terminal it waits, and goes on by itself. The person is somewhere else meanwhile.
    let waits = "The question stays for 10 minutes.\r\n";
    let while_it_waits = |shown: &str, allow| {
        let answer = || tokio::runtime::Runtime::new().unwrap().block_on(answers(shown, allow));
        thread::scope(|all| all.spawn(answer).join().unwrap());
    };
    let args = ["invite", "create", "--days", "1"];
    let (code, shown) = at_a_terminal_when(home, &args, waits, "", |shown| while_it_waits(shown, true));
    assert_eq!(code, Some(0), "{shown}");
    assert!(shown.starts_with("Create a link that lets people in?\n10 people, for 1 day\n"), "{shown}");
    let link = behind(&shown, "/stroopwafel/invite#");
    let (code, shown) = at_a_terminal_when(home, &args, waits, "", |shown| while_it_waits(shown, false));
    assert_eq!(code, Some(3), "{shown}");
    assert!(shown.ends_with("Somebody said no to this in the browser.\n"), "{shown}");

    // The action says which token asked, and the server log says nothing about the workspace.
    let log = fs::read_to_string(&server.log).unwrap();
    assert_eq!(actions(&log), [SET_UP]);
    let (code, shown, _) = run(home, &["workspace", "list-actions"]);
    assert_eq!(code, Some(0));
    assert!(shown.contains("Allow for the token “laptop”"), "{shown}");
    for secret in [secret, question, link, token] {
        assert!(!log.contains(secret), "{log}");
    }
}

/// A workspace goes with all that is in it, so a person says yes to that; to bring it back a token is enough.
#[tokio::test]
async fn deletes_a_workspace() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, there) = signed_in(home).await;
    let at = async |op: &str, cookie: &str, input: Value| {
        let res = post(&server, op, cookie, input.to_string()).await;
        assert_eq!(res.status(), 200, "{op}");
        let new = res.headers().get("set-cookie").map(|value| value.to_str().unwrap().split(';').next().unwrap());
        (new.unwrap_or(cookie).to_string(), res.json::<Value>().await.unwrap())
    };
    let (_, start) = at("passkey.start", &cookie, json!({})).await;
    let (key, credential) = passkey::Passkey::make(&start, &server.url());
    let input = json!({"attempt": start["attempt"], "credential": credential});
    let (cookie, _) = at("passkey.finish", &cookie, input).await;
    let secret = server_token(&server, &cookie, "manage").await;
    assert_eq!(login(home, &server.url(), &secret).0, Some(0));

    let args = ["workspace", "delete", "stroopwafel"];
    let asks = || {
        let (code, stdout, stderr) = run(home, &args);
        assert_eq!((code, stdout.as_str()), (Some(7), ""), "{stderr}");
        let about = "Delete a workspace, with everything in it?\n/stroopwafel, “Stroopwafel Software”, 1 person\nFor 14 days a server admin can restore it.\n";
        assert!(stderr.starts_with(about), "{stderr}");
        let behind = |text: &str| stderr.lines().find_map(|line| line.split_once(text)).unwrap().1.trim().to_string();
        (behind("/account/allow#"), behind("--question "))
    };
    // No, and nothing happened.
    let (page, question) = asks();
    at("allow.answer", &cookie, json!({"secret": page, "allow": false})).await;
    let with = |question: &str| run(home, &[&args[..], &["--question", question]].concat());
    let (code, _, stderr) = with(&question);
    assert_eq!((code, stderr.as_str()), (Some(3), "Somebody said no to this in the browser.\n"));
    assert_eq!(run(home, &["channels", "--server", &there]).0, Some(0));

    // Allow, with her passkey.
    let (page, question) = asks();
    let (_, shown) = at("allow.show", &cookie, json!({"secret": page})).await;
    let credential = key.show(&shown["start"], &server.url());
    let input = json!({"secret": page, "allow": true, "attempt": shown["start"]["attempt"], "credential": credential});
    let (_, done) = at("allow.answer", &cookie, input).await;
    assert_eq!(done["outcome"], "done");
    let (code, stdout, stderr) = with(&question);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("stroopwafel") && stdout.contains("sanne"), "{stdout}");
    assert_eq!(run(home, &["channels", "--server", &there]).0, Some(3));
    assert!(run(home, &["workspace", "list"]).1.contains("sanne"), "it says who deleted it");
    // It is so already.
    assert_eq!(run(home, &args).0, Some(0));

    let (code, _, stderr) = run(home, &["workspace", "restore", "stroopwafel"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(run(home, &["channels", "--server", &there]).0, Some(0));
    let log = fs::read_to_string(&server.log).unwrap();
    // Without a workspace the token and who has it are of the server.
    let did = [
        SET_UP,
        "op=workspace.delete by=1 token=1 on=workspace id=1 via=web",
        "op=workspace.restore by=1 token=1 on=workspace id=1 via=cli",
    ];
    assert_eq!(actions(&log), did);
}

#[tokio::test]
async fn watch() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, sanne, there) = signed_in(home).await;
    let invite: Value = post(&server, "invite.create", &sanne, "{}".into()).await.json().await.unwrap();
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
    say(&server, &ben, "@sanne for you").await;
    say(&server, &sanne, "@sanne from yourself").await;
    say(&server, &sanne, "live").await;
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
    // The same session: the name of a cookie has the port in it.
    let port = |addr: &str| addr.rsplit_once(':').unwrap().1.to_string();
    let ben_there = ben.replace(&port(&addr), &port(&other.addr));
    say(&other, &ben_there, "@sanne while you were away").await;
    say(&other, &ben_there, "for nobody again").await;
    other.end("-TERM").await;
    let server = start_at(&addr);
    assert_eq!([all.note(), mine.note()], ["Connected again."; 2]);
    say(&server, &ben, "@sanne live again").await;

    heard.extend(all.until("@sanne live again"));
    let texts: Vec<_> = heard.iter().filter_map(|event| event["data"]["message"]["text"].as_str()).collect();
    let said = [
        "for nobody",
        "@sanne for you",
        "@sanne from yourself",
        "live",
        "@sanne while you were away",
        "for nobody again",
        "@sanne live again",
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
    let tokens: Value = post(&server, "token.list", &sanne, "{}".into()).await.json().await.unwrap();
    let revoke = json!({"token_id": tokens["items"][0]["id"], "sure": true}).to_string();
    assert_eq!(post(&server, "token.revoke", &sanne, revoke).await.status(), 200);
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

/// contract.md, section 5: somebody who is taken out of the workspace.
#[tokio::test]
async fn watch_ends_with_whoever_is_taken_out() {
    let (home, his) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (server, sanne, there) = signed_in(home.path()).await;
    let invite: Value = post(&server, "invite.create", &sanne, "{}".into()).await.json().await.unwrap();
    let invite = invite["url"].as_str().unwrap().split_once("/invite#").unwrap().1;
    let ben = come_in(&server, "invite", json!({"token": invite, "handle": "ben", "name": "Ben Okafor"})).await;
    let ben = ben.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let (code, _, stderr) = login(his.path(), &there, &token(&server, &ben).await);
    assert_eq!(code, Some(0), "{stderr}");
    let mut watch = moot(his.path());
    watch.arg("watch");
    let watch = Watch::of(watch, "ben");
    assert_eq!(
        post(&server, "user.deactivate", &sanne, json!({"user": "ben", "sure": true}).to_string()).await.status(),
        200
    );
    let (code, _, notes) = watch.end();
    assert_eq!((code, notes), (Some(3), vec!["There is no workspace here, or you are not in it.".to_string()]));
}

/// While it was away so much time went by that not all is there any more, or a backup was put back.
#[tokio::test]
async fn watch_goes_on_after_a_reset() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, sanne, _) = signed_in(home).await;
    let (all, mine) = (Watch::start(home, &[]), Watch::start(home, &["--mentions"]));
    say(&server, &sanne, "before").await;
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
    say(&server, &sanne, "after").await;
    let heard = all.until("after");
    assert_eq!(heard[0]["type"], "reset");
    let messages = heard.iter().filter(|event| event["type"] == "message.created");
    assert_eq!(messages.count(), 1, "{heard:?}");
    assert!(mine.events.try_recv().is_err(), "a reset is no mention");
}

/// Whoever stops and starts again misses nothing, with the place of the last line.
#[tokio::test]
async fn watch_since() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, sanne, _) = signed_in(home).await;
    let invite: Value = post(&server, "invite.create", &sanne, "{}".into()).await.json().await.unwrap();
    let invite = invite["url"].as_str().unwrap().split_once("/invite#").unwrap().1;
    let ben = come_in(&server, "invite", json!({"token": invite, "handle": "ben", "name": "Ben Okafor"})).await;
    let ben = ben.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let texts = |heard: &[Value]| -> Vec<String> {
        let messages = heard.iter().filter(|event| event["type"] == "message.created");
        messages.map(|event| event["data"]["message"]["text"].as_str().unwrap().to_string()).collect()
    };

    let first = Watch::start(home, &[]);
    say(&server, &ben, "@sanne one").await;
    let place = first.until("@sanne one").pop().unwrap()["seq"].to_string();
    drop(first);
    say(&server, &ben, "two").await;
    say(&server, &ben, "@sanne three").await;
    let (all, mine) =
        (Watch::start(home, &["--since", &place]), Watch::start(home, &["--mentions", "--since", &place]));
    say(&server, &ben, "@sanne four").await;
    assert_eq!(texts(&all.until("@sanne four")), ["two", "@sanne three", "@sanne four"]);
    assert_eq!(texts(&mine.until("@sanne four")), ["@sanne three", "@sanne four"]);
    drop((all, mine));

    // A place that is not there any more, such as after a backup was put back: they are told, and it goes on from now.
    for more in [&[][..], &["--mentions"]] {
        let watch = Watch::start(home, &[more, &["--since", "1000000"]].concat());
        assert_eq!(watch.event()["type"], "reset", "{more:?}");
        assert_eq!(watch.note(), "Some of what happened is not there any more. It goes on from now.");
        say(&server, &ben, "@sanne five").await;
        assert_eq!(texts(&watch.until("@sanne five")), ["@sanne five"], "{more:?}");
    }

    for (wrong, why) in [("-1", "the least is 0"), ("yesterday", "that is no whole number")] {
        let (code, _, stderr) = run(home, &["watch", &format!("--since={wrong}")]);
        let says = format!("Invalid value '{wrong}' for '--since <seq>': {why}. moot watch --help shows how.\n");
        assert_eq!((code, stderr), (Some(2), says));
    }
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

    let (code, stdout, stderr) = run(home, &["read", "general", "--limit", "2"]);
    assert_eq!(code, Some(0));
    assert!(stderr.starts_with("There are older ones: --before ") && stderr.lines().count() == 1, "{stderr}");
    let lines: Vec<_> = stdout.lines().collect();
    assert!(lines.len() == 3 && lines[0].starts_with("id  time "), "{stdout}");
    assert!(lines[1].ends_with("  red \\u{1b}[31m\\u{1b}]0;title\\u{7} \\u{202e}txt"), "{stdout}");
    let words: Vec<_> = lines[2].split_whitespace().collect();
    let [_, day, time, "#general", "@sanne", "last"] = words[..] else { panic!("{stdout}") };
    assert!(day.len() == 10 && day.starts_with("20") && time.len() == 6 && time.ends_with('Z'), "{stdout}");

    let (code, stdout, stderr) = run(home, &["read", "general", "--limit", "2", "--json"]);
    assert_eq!((code, stdout.lines().count(), stderr.as_str()), (Some(0), 1, ""), "it is in the JSON");
    assert!(!stdout.contains(['\u{1b}', '\u{202e}']) && stdout.ends_with("}\n"), "{stdout}");
    let page: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!((&page["count"], &page["has_older"]), (&json!(2), &json!(true)));
    assert_eq!(page["items"][0]["text"], hostile);

    let (_, stdout, _) = run(home, &["token", "list", "--json"]);
    let list: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!((&list["count"], &list["limit"], &list["next_cursor"]), (&json!(1), &json!(50), &Value::Null));
    let (code, stdout, stderr) = run(home, &["read", "general", "--after", "999999"]);
    assert_eq!((code, stdout.as_str(), stderr.as_str()), (Some(0), "", "There is nothing to show.\n"));

    // An answer without fields.
    let done = (Some(0), String::new(), "Done.\n".to_string());
    assert_eq!(run(home, &["message", "delete", &id.to_string(), "--sure"]), done);
    let done = (Some(0), "{}\n".to_string(), String::new());
    assert_eq!(run(home, &["typing", "start", "general", "--json"]), done);

    // The help of what somebody typed, and the first page.
    let (code, page, _) = run(home, &["message", "send", "--help"]);
    assert_eq!(code, Some(0));
    assert!(page.starts_with("Send a message to a channel or a person\n\nYou have to be in the channel. "), "{page}");
    let (code, page, _) = run(home, &["help"]);
    assert!(code == Some(0) && page.contains("\nChat:\n  read          List the messages"), "{page}");
    assert_eq!(run(home, &[]), (Some(2), String::new(), page));
}

/// `moot read general | head -1`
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
        let mut read = moot(home);
        let read = read.args(["read", "general"]).args(more).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = read.spawn().unwrap();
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

    // A start prints none where stdout is no terminal: that is most often a log. It says how to make one.
    let server = Server::start_ready(home.path(), &folder, &[]);
    let log = fs::read_to_string(&server.log).unwrap();
    let waits = "Nobody has set up this moot yet. moot setup-link makes the link.\n";
    assert_eq!(log.matches(waits).count(), 1, "{log}");
    assert_eq!(server.end("-TERM").await.1, "");
    let server = Server::start_ready(home.path(), &folder, &[]);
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
    // The command makes another one each time. Only the latest works.
    let (first, second, last) = (made(&[]), made(&[]), made(&[]));
    for link in [&first, &second] {
        let (status, body) = set_up(&server, link).await;
        assert_eq!((status, &body["error"]["message"]), (404, &json!("This setup link doesn’t work.")));
    }
    assert_eq!(set_up(&server, &last).await.0, 200);

    let done = (Some(5), String::new(), "moot is already set up.\n".to_string());
    assert_eq!(run(home.path(), &["setup-link", folder[0], folder[1]]), done);
    let (_, stdout, log) = server.end("-TERM").await;
    assert_eq!(stdout, "");
    assert_eq!(log.matches("Done. op=setup-link on=server").count(), 6, "{log}");
    assert!([first, second, last].iter().all(|link| !log.contains(link.split_once('#').unwrap().1)), "{log}");
    // Set up, it says nothing of a link any more.
    let (_, stdout, log) = Server::start_ready(home.path(), &folder, &[]).end("-TERM").await;
    assert!(stdout.is_empty() && !log.contains("setup-link"), "{log}");
}

/// testing.md, section 2.7: beside a running server, which finds the link in the database.
#[tokio::test]
async fn sign_in_link() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let folder = ["--data", data.to_str().unwrap()];
    let make = |handle: &str, more: &[&str]| run(home.path(), &[&["sign-in-link", handle], &folder[..], more].concat());
    let no_moot = format!("There is no moot in {}. Is the server using another one? Pass --data.\n", data.display());
    assert_eq!(make("sanne", &[]), (Some(4), String::new(), no_moot));
    assert!(!data.exists(), "it made something");

    let server = Server::start(home.path(), &folder, &[]);
    let nobody = |handle: &str| (Some(4), String::new(), format!("There is nobody called @{handle} on this server.\n"));
    assert_eq!(make("sanne", &[]), nobody("sanne"));
    assert_eq!(set_up(&server, &server.setup_link.clone().unwrap()).await.0, 200);
    let made = |handle: &str, more: &[&str], start: &str| {
        let (code, link, stderr) = make(handle, more);
        assert_eq!((code, stderr.as_str(), link.lines().count()), (Some(0), "", 1), "{link}");
        let token = link.trim_end().strip_prefix(&format!("{start}/link#")).unwrap_or_else(|| panic!("{link}"));
        assert_eq!(token.len(), 43);
        token.to_string()
    };
    let before = made("sanne", &[], "http://localhost:8484");
    let link = made(" @Sanne", &["--url", "https://chat.example.com"], "https://chat.example.com");
    assert_eq!(make("ben", &[]), nobody("ben"));

    let sign_in = async |token: &str| post(&server, "auth.use_link", "", json!({"token": token}).to_string()).await;
    assert_eq!(sign_in(&before).await.status(), 404);
    let res = sign_in(&link).await;
    assert_eq!(res.status(), 200);
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    assert_eq!(post(&server, "client.boot", &cookie, "{}".into()).await.status(), 200);
    assert_eq!(sign_in(&link).await.status(), 404);

    // The owner sees both made from the command line, but not the one she makes herself.
    let own: Value = post(&server, "account.sign_in_link", &cookie, "{}".into()).await.json().await.unwrap();
    let own = own["url"].as_str().unwrap().split_once("/link#").unwrap().1.to_string();
    let mine: Value = post(&server, "account.show", &cookie, "{}".into()).await.json().await.unwrap();
    let links = mine["sign_in_links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|one| one["by_id"].is_null() && one["at"].is_i64()));
    let (_, stdout, log) = server.end("-TERM").await;
    assert_eq!(stdout, "");
    assert_eq!(actions(&log), [SET_UP]);
    assert_eq!(log.matches("Done. op=sign-in-link on=account id=1").count(), 2, "{log}");
    assert!([before, link, own].iter().all(|token| !log.contains(token.as_str())), "{log}");
    // While stopped, the command leaves the line for the next start. A further start does not repeat it.
    let offline = made("sanne", &[], "http://localhost:8484");
    for count in [1, 0] {
        let log = Server::start_ready(home.path(), &folder, &[]).end("-TERM").await.2;
        assert_eq!(log.matches("Done. op=sign-in-link on=account id=1").count(), count, "{log}");
        assert!(!log.contains(&offline));
    }
}

/// The new version is installed, and the old server still runs: bringing its database to the new version would break it.
#[tokio::test]
async fn links_leave_an_older_database_as_it_is() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("server.db");
    drop(Store::open(&file, Kind::Server, Clock::default()).unwrap());
    let store = Store::open(&file, Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("PRAGMA user_version = 0")?)).await.unwrap();
    drop(store);
    let before = fs::read(&file).unwrap();
    for command in [&["setup-link"][..], &["sign-in-link", "sanne"]] {
        let out = moot(home.path()).args(command).arg("--data").arg(home.path()).output().unwrap();
        refused(out, "This data is from an older moot. Start the server with this version first.\n");
        assert!(fs::read(&file).unwrap() == before, "the file changed");
    }
}

/// Listens at an address of its own, and answers each request with what this makes of it. Nothing at all: the line breaks.
fn stand_in(mut answer: impl FnMut(&[u8]) -> Vec<u8> + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.unwrap();
            // To the end of the request: closing before that would break the connection.
            let (mut asked, mut part) = (Vec::new(), [0; 1024]);
            while !is_whole(&asked) {
                let size = client.read(&mut part).unwrap();
                assert!(size > 0, "it broke off after {asked:?}");
                asked.extend_from_slice(&part[..size]);
            }
            let _ = client.write_all(&answer(&asked));
        }
    });
    url
}

fn is_whole(request: &[u8]) -> bool {
    let request = String::from_utf8_lossy(request).to_lowercase();
    let Some((head, body)) = request.split_once("\r\n\r\n") else { return false };
    let size = head.lines().find_map(|line| line.strip_prefix("content-length: "));
    body.len() >= size.map_or(0, |size| size.parse().unwrap())
}

fn answer(status: &str, body: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

/// contract.md, section 1: an old command line goes on working with a server that knows more.
#[test]
fn a_newer_server() {
    let home = tempfile::tempdir().unwrap();
    let ask = |status: &'static str, body: &str| {
        let body = body.to_string();
        let url = stand_in(move |_| answer(status, &body));
        let (code, stdout, stderr) = run(home.path(), &["server", "info", "--server", &url]);
        let (same, _, json) = run(home.path(), &["server", "info", "--server", &url, "--json"]);
        assert_eq!((same, stdout.as_str()), (code, ""));
        assert_eq!(json.lines().count(), 1, "{json}");
        (code, stderr, serde_json::from_str::<Value>(&json).unwrap()["error"].take())
    };
    for (status, number, exit) in [("409 Conflict", 409, 5), ("418 I'm a teapot", 418, 1), ("503 Busy", 503, 6)] {
        let mut error =
            json!({"code": "out_of_tea", "message": "There is no tea.", "field": null, "kettle": {"litres": 2}});
        let (code, stderr, got) = ask(status, &json!({ "error": error }).to_string());
        assert_eq!((code, stderr.as_str()), (Some(exit), "There is no tea.\n"));
        error["status"] = json!(number);
        error["retryable"] = json!(exit == 6);
        assert_eq!(got, error);
    }
    // The page of a proxy has no code and no sentence.
    let (code, stderr, got) = ask("503 Service Unavailable", "<html><h1>503</h1></html>");
    assert!(code == Some(6) && stderr.contains("is not moot (status 503 Service Unavailable)"), "{code:?} {stderr}");
    assert_eq!((&got["code"], &got["status"]), (&json!("unavailable"), &json!(null)));
    assert_eq!(got["retryable"], true);
}

/// A proxy before this server, that breaks the line after a message was sent, as often as the number says. `answers`: what the server may say.
fn breaks_sends(server: &Server, answers: &'static [&'static str]) -> (String, Arc<AtomicUsize>) {
    let (breaks, addr) = (Arc::new(AtomicUsize::new(0)), server.addr.clone());
    let left = Arc::clone(&breaks);
    let proxy = stand_in(move |asked| {
        // Closed after the answer, so that its end is the end.
        let end = asked.iter().position(|byte| *byte == b'\n').unwrap() + 1;
        let mut there = TcpStream::connect(&addr).unwrap();
        there.write_all(&[&asked[..end], b"connection: close\r\n", &asked[end..]].concat()).unwrap();
        let mut answer = Vec::new();
        there.read_to_end(&mut answer).unwrap();
        let known = answers.iter().any(|status| answer.starts_with(format!("HTTP/1.1 {status}").as_bytes()));
        assert!(known, "{}", String::from_utf8_lossy(&answer));
        let is_send = asked.starts_with(b"POST /stroopwafel/api/v1/message.send ");
        let breaks = is_send && left.try_update(Relaxed, Relaxed, |left| left.checked_sub(1)).is_ok();
        if breaks { Vec::new() } else { answer }
    });
    (proxy, breaks)
}

/// contract.md, section 1, "A second try": a proxy that breaks the line after the server has done it.
#[tokio::test]
async fn sent_once() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, _) = signed_in(home).await;
    let (proxy, breaks) = breaks_sends(&server, &["200"]);
    let there = format!("{proxy}/stroopwafel");
    assert_eq!(login(home, &there, &token(&server, &cookie).await).0, Some(0));
    let texts = || {
        let (_, log, stderr) = run(home, &["read", "general", "--json"]);
        let log: Value = serde_json::from_str(&log).unwrap_or_else(|_| panic!("{stderr}"));
        let texts = log["items"].as_array().unwrap().iter().map(|one| one["text"].as_str().unwrap().to_string());
        texts.collect::<Vec<_>>()
    };
    let start = texts().len();
    let sent = |out: (Option<i32>, String, String)| -> Value {
        assert_eq!((out.0, out.2.as_str()), (Some(0), ""));
        serde_json::from_str(&out.1).unwrap()
    };

    // Once: nobody notices. The long form is the same command.
    for (n, words) in [&["send", "general", "one"][..], &["message", "send", "general", "two"]].iter().enumerate() {
        breaks.store(1, Relaxed);
        sent(run(home, &[words, &["--json"][..]].concat()));
        assert_eq!((breaks.load(Relaxed), texts().len()), (0, start + n + 1));
    }

    // Twice: it says how to go on, and that is still one message.
    breaks.store(2, Relaxed);
    let (code, _, stderr) = run(home, &["send", "general", "three", "--json"]);
    let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
    assert_eq!((code, &error["code"], &error["status"]), (Some(6), &json!("unavailable"), &json!(null)));
    assert_eq!(error["retryable"], false, "the same command would send it twice");
    let message = error["message"].as_str().unwrap();
    let (_, nonce) = message.split_once(" It may have been sent. To try again, add --nonce ").unwrap();
    let nonce = nonce.strip_suffix(" to the same command.").unwrap();
    assert_eq!(texts().len(), start + 3);
    let again = sent(run(home, &["send", "general", "three", "--json", "--nonce", nonce]));
    assert_eq!(again["text"], "three");
    assert_eq!(texts()[start..], ["one", "two", "three"]);

    // With a nonce of one's own the same command is safe as it is.
    let own = ["send", "general", "four", "--nonce", "mine-4", "--json"];
    breaks.store(2, Relaxed);
    let (code, _, stderr) = run(home, &own);
    let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
    assert_eq!((code, &error["retryable"]), (Some(6), &json!(true)));
    let message = error["message"].as_str().unwrap();
    assert!(message.ends_with(" It may have been sent. The same command again does not send it twice."), "{message}");
    assert_eq!(sent(run(home, &own))["text"], "four");
    assert_eq!(texts().len(), start + 4);

    // Nobody listens there: nothing went out.
    server.end("-TERM").await;
    let (code, _, stderr) = run(home, &["send", "general", "five", "--server", "http://127.0.0.1:1/test"]);
    assert_eq!(code, Some(6), "{stderr}");
    assert!(!stderr.contains("sent"), "{stderr}");
}

/// The same with a file on this computer: it is there once too, and so is the message.
#[tokio::test]
async fn sent_once_with_a_file() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, _) = signed_in(home).await;
    let (proxy, breaks) = breaks_sends(&server, &["200", "409"]);
    assert_eq!(login(home, &format!("{proxy}/stroopwafel"), &token(&server, &cookie).await).0, Some(0));
    for name in ["plan.txt", "list.txt"] {
        fs::write(home.join(name), format!("this is {name}")).unwrap();
    }
    let error = |args: &[&str]| {
        let (code, stdout, stderr) = run(home, args);
        assert_eq!(stdout, "");
        (code, serde_json::from_str::<Value>(&stderr).unwrap()["error"].take())
    };
    let messages = || {
        let log: Value = serde_json::from_str(&run(home, &["read", "general", "--json"]).1).unwrap();
        log["items"].as_array().unwrap().iter().filter(|one| one["text"] == "The plans.").cloned().collect::<Vec<_>>()
    };

    let command = ["send", "general", "The plans.", "--json", "--files", "plan.txt", "--files", "list.txt"];
    breaks.store(2, Relaxed);
    let (code, first) = error(&command);
    assert_eq!((code, &first["retryable"]), (Some(6), &json!(false)));
    let how =
        first["message"].as_str().unwrap().split_once(" It may have been sent. To try again, add --nonce ").unwrap().1;
    let (nonce, rest) = how.split_once(" to the same command, and write --files ").unwrap();
    let ids = rest.strip_suffix(" in place of the paths.").unwrap();
    let sent = messages();
    assert_eq!(sent.len(), 1);
    let of_files = |message: &Value| -> Vec<(String, String)> {
        let files = message["files"].as_array().unwrap().iter();
        files.map(|file| (file["id"].to_string(), file["name"].as_str().unwrap().into())).collect()
    };
    let (one, two) = ids.split_once(',').unwrap();
    assert_eq!(of_files(&sent[0]), [(one.into(), "plan.txt".into()), (two.into(), "list.txt".to_string())]);

    // What the error names: the same message, and still one.
    let (code, again, stderr) =
        run(home, &["send", "general", "The plans.", "--json", "--nonce", nonce, "--files", ids]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert_eq!(serde_json::from_str::<Value>(&again).unwrap()["id"], sent[0]["id"]);
    // Whoever leaves the paths there hears which message it is.
    let (code, conflict) = error(&[&command[..], &["--nonce", nonce]].concat());
    assert_eq!((code, &conflict["code"]), (Some(5), &json!("conflict")));
    assert!(conflict["message"].as_str().unwrap().contains(&sent[0]["id"].to_string()), "{conflict}");
    assert_eq!(messages(), sent);

    // With a nonce of one's own the ids are all that changes.
    breaks.store(2, Relaxed);
    let (_, own) = error(&["send", "general", "Mine.", "--json", "--nonce", "mine-1", "--files", "plan.txt"]);
    let own = own["message"].as_str().unwrap();
    assert!(own.contains(" To try again, write --files ") && !own.contains("--nonce"), "{own}");
    server.end("-TERM").await;
}

/// contract.md, section 1: a field that takes an upload takes a path, and `moot download` never leaves the folder or writes over a file.
#[tokio::test]
async fn a_file_there_and_back() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (_server, _, _) = signed_in(home).await;
    let ok = |args: &[&str]| {
        let (code, stdout, stderr) = run(home, args);
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{args:?}");
        stdout
    };
    let json = |args: &[&str]| serde_json::from_str::<Value>(&ok(&[args, &["--json"][..]].concat())).unwrap();
    let work = home.join("work");
    fs::create_dir(&work).unwrap();
    // Not text, and longer than one piece.
    let plan: Vec<u8> = b"%PDF-1.7\n".iter().copied().chain((0..300_000_u32).map(|n| (n * 7 % 251) as u8)).collect();
    fs::write(work.join("plan.pdf"), &plan).unwrap();
    fs::write(work.join("notes.md"), "# Notes").unwrap();
    fs::write(home.join("12"), "twelve").unwrap();

    // Paths and ids beside each other, in the order that was typed.
    let notes = json(&["file", "upload", "work/notes.md"]);
    assert_eq!((&notes["upload_url"], &notes["expires_at"]), (&json!(null), &json!(null)));
    let notes_id = notes["file"]["id"].to_string();
    let sent = json(&["send", "general", "Two.", "--files", "work/plan.pdf", "--files", &notes_id, "--files", "./12"]);
    let files = sent["files"].as_array().unwrap();
    let about: Vec<_> =
        files.iter().map(|file| (file["name"].as_str().unwrap(), file["type"].as_str().unwrap())).collect();
    let unknown = "application/octet-stream";
    assert_eq!(about, [("plan.pdf", "application/pdf"), ("notes.md", "text/markdown"), ("12", unknown)]);
    let plan_id = files[0]["id"].to_string();
    // Somebody at a terminal sees which number to give to `moot download`.
    for args in [&["read", "general"][..], &["message", "show", &sent["id"].to_string()]] {
        let shown = ok(args);
        assert!(shown.contains(&format!("[file {plan_id}: plan.pdf]")), "{shown}");
    }

    // A program says where, for what comes into a project with a name of somebody else can be run or obeyed there: `CLAUDE.md`.
    for name in ["CLAUDE.md", "GNUmakefile"] {
        let id = json(&["file", "upload", name, "--content", "aGk="])["file"]["id"].to_string();
        for args in [
            &["download", &id][..],
            &["file", "download", &id],
            &["download", &id, "."],
            &["download", &id, "./"],
            &["download", &id, "work"],
            &["download", &id, "work", "--inline"],
        ] {
            let (code, stdout, stderr) = run(home, args);
            let says = format!(
                "Say where to save it, and under which name: moot download {id} <folder>/<name>. Its own name was given by \
                 somebody else, and a program could run a file with that name, or obey it.\n"
            );
            assert_eq!((code, stdout.as_str(), stderr), (Some(2), "", says));
        }
        let (_, _, stderr) = run(home, &["download", &id, "--json"]);
        let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
        assert_eq!((&error["code"], &error["field"]), (&json!("invalid"), &json!("path")));
        assert!(!home.join(name).exists() && !work.join(name).exists());
    }

    // Somebody at a terminal gets it here, with its own name. Elsewhere; in a folder; and on stdout.
    let (code, shown) = at_a_terminal(home, &["download", &plan_id], "");
    assert_eq!((code, shown.as_str()), (Some(0), "plan.pdf\n"));
    assert!(fs::read(home.join("plan.pdf")).unwrap() == plan);
    let saved = json(&["file", "download", &plan_id, "work/new.pdf"]);
    assert_eq!((&saved["path"], &saved["file"]["id"]), (&json!("work/new.pdf"), &files[0]["id"]));
    assert!(fs::read(work.join("new.pdf")).unwrap() == plan);
    let in_work = |id: &str| at_a_terminal(home, &["download", id, "work"], "");
    assert_eq!(in_work(&files[2]["id"].to_string()), (Some(0), "work/12\n".into()));
    let out = moot(home).args(["download", &plan_id, "-"]).output().unwrap();
    assert!(out.status.success() && out.stdout == plan && out.stderr.is_empty());
    let inline = json(&["download", &notes_id, "--inline"]);
    assert_eq!((&inline["content"], home.join("notes.md").exists()), (&json!("# Notes"), false));

    // What is there stays, whichever way it is named, and also a link to nowhere.
    fs::write(home.join("plan.pdf"), "mine").unwrap();
    std::os::unix::fs::symlink(home.join("elsewhere"), home.join("link")).unwrap();
    let there = format!("There is already a plan.pdf here. Say where to save it: moot download {plan_id} <path>\n");
    assert_eq!(at_a_terminal(home, &["download", &plan_id], ""), (Some(5), there));
    assert_eq!(at_a_terminal(home, &["download", &plan_id, "."], "").0, Some(5));
    for path in ["plan.pdf", "link", "work/plan.pdf"] {
        let (code, _, stderr) = run(home, &["download", &plan_id, path]);
        let says = format!("There is already a {path}, and moot never writes over a file. Say another path.\n");
        assert_eq!((code, stderr), (Some(5), says));
    }
    assert_eq!(fs::read_to_string(home.join("plan.pdf")).unwrap(), "mine");
    assert!(!home.join("elsewhere").exists());
    assert_eq!(run(home, &["download", &plan_id, "nowhere/x.pdf"]).0, Some(2));

    // Names that somebody else chose.
    fs::write(home.join(".zshrc"), "mine too").unwrap();
    for (name, here) in [("../x", "x"), (".zshrc", "zshrc"), ("..", "file")] {
        let id = json(&["file", "upload", name, "--content", "aGk="])["file"]["id"].to_string();
        assert_eq!(in_work(&id), (Some(0), format!("work/{here}\n")), "{name}");
        assert_eq!(fs::read_to_string(work.join(here)).unwrap(), "hi");
    }
    assert!(!home.join("x").exists());
    assert_eq!(fs::read_to_string(home.join(".zshrc")).unwrap(), "mine too");

    // A picture for oneself. Its size is not said, and the bytes decide what it is.
    let picture = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 40]].concat();
    fs::write(home.join("sanne.png"), &picture).unwrap();
    let sanne = json(&["user", "update", "--avatar", "sanne.png"]);
    assert!(sanne["user"]["avatar_url"].as_str().is_some_and(|url| url.contains("/files/")), "{sanne}");

    // Nothing is sent before all of it can be read.
    let next = || json(&["file", "upload", "work/notes.md"])["file"]["id"].as_i64().unwrap();
    let before = next();
    for (path, why) in [
        ("nothing.pdf", "Cannot read nothing.pdf: there is no such file."),
        ("work", "work is a folder. Send a file."),
        ("/dev/null", "/dev/null is not a file."),
    ] {
        let (code, _, stderr) = run(home, &["send", "general", "x", "--files", "plan.pdf", "--files", path, "--json"]);
        let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
        assert_eq!((code, &error["message"], &error["field"]), (Some(2), &json!(why), &json!("file_ids")));
    }
    assert_eq!(next(), before + 1, "something was uploaded");
    // What the server refuses while it still comes is said, and not that the line broke. The limit is 50 MB.
    File::create(home.join("big.mov")).unwrap().set_len(50_000_001).unwrap();
    let (code, _, stderr) = run(home, &["file", "upload", "big.mov"]);
    assert_eq!((code, stderr.as_str()), (Some(2), "big.mov is too big. The limit is 50 MB.\n"));
    let (code, _, stderr) = run(home, &["file", "upload", "nothing.pdf"]);
    assert_eq!((code, stderr.as_str()), (Some(2), "Cannot read nothing.pdf: there is no such file.\n"));
}

/// contract.md, section 1: no clock runs on the whole of a file. Only one that stands still is given up.
#[test]
fn a_slow_file() {
    const SIZE: usize = 6_000_000;
    const STILL: Duration = Duration::from_millis(1000);
    /// A server for one file: it moves a tenth of it, waits, and so on, up to this many tenths.
    fn slow(tenths: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let there = url.clone();
        let serve = move |client: TcpStream| {
            let mut client = BufReader::new(client);
            let (mut head, mut size) = (String::new(), 0);
            while !head.ends_with("\r\n\r\n") {
                let start = head.len();
                assert!(client.read_line(&mut head).unwrap() > 0, "{head}");
                if let Some(says) = head[start..].to_lowercase().strip_prefix("content-length: ") {
                    size = says.trim().parse().unwrap();
                }
            }
            let file = json!({"id": 1, "name": "big.bin", "type": "application/octet-stream", "size": SIZE});
            let mut tenth = vec![7; SIZE / 10];
            if head.starts_with("POST /test/api/v1/file.") {
                client.read_exact(&mut vec![0; size]).unwrap();
                let output = json!({
                    "file": file, "expires_at": 1, "upload_url": format!("{there}/test/api/v1/files?key=x"),
                    "download_url": format!("{there}/test/files/1/big.bin?key=x"),
                });
                client.get_mut().write_all(&answer("200 OK", &output.to_string())).unwrap();
            } else if head.starts_with("POST /test/api/v1/files?key=x ") {
                assert!(size == SIZE && !head.contains("authorization"), "{head}");
                for _ in 0..tenths {
                    thread::sleep(STILL / 4);
                    client.read_exact(&mut tenth).unwrap();
                }
                if tenths < 10 {
                    thread::sleep(STILL * 30);
                }
                client.get_mut().write_all(&answer("200 OK", &file.to_string())).unwrap();
            } else {
                assert!(head.starts_with("GET /test/files/1/big.bin?key=x "), "{head}");
                let start = format!("HTTP/1.1 200 OK\r\ncontent-length: {SIZE}\r\nconnection: close\r\n\r\n");
                client.get_mut().write_all(start.as_bytes()).unwrap();
                for _ in 0..tenths {
                    thread::sleep(STILL / 4);
                    client.get_mut().write_all(&tenth).unwrap();
                }
                if tenths < 10 {
                    thread::sleep(STILL * 30);
                }
            }
        };
        thread::spawn(move || {
            for client in listener.incoming() {
                let (serve, client) = (serve.clone(), client.unwrap());
                thread::spawn(move || serve(client));
            }
        });
        url
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    fs::write(home.join("up.bin"), vec![7; SIZE]).unwrap();
    let run = |url: &str, args: &[&str]| {
        let there = format!("{url}/test");
        fs::create_dir_all(home.join(".config/moot")).unwrap();
        let logins = json!({"last": there, "logins": {&there: "moot_not-a-real-token"}}).to_string();
        fs::write(home.join(".config/moot/logins.json"), logins).unwrap();
        let start = Instant::now();
        let out = moot(home).args(args).env("MOOT_TEST_STALL", STILL.as_millis().to_string()).output().unwrap();
        (out.status.code(), text(out.stdout), text(out.stderr), start.elapsed())
    };

    let whole = slow(10);
    let (code, _, stderr, took) = run(&whole, &["file", "upload", "up.bin"]);
    assert!(code == Some(0) && took > STILL * 2, "{took:?} {stderr}");
    let (code, stdout, stderr, took) = run(&whole, &["download", "1", "big.bin"]);
    assert!(code == Some(0) && took > STILL * 2, "{took:?} {stderr}");
    assert_eq!(stdout, "big.bin\n");
    assert!(fs::read(home.join("big.bin")).unwrap() == fs::read(home.join("up.bin")).unwrap());

    fs::remove_file(home.join("big.bin")).unwrap();
    let stops = slow(3);
    let says = format!("The line to moot at {stops}/test stopped: nothing moved for 1 seconds.\n");
    for args in [&["file", "upload", "up.bin"][..], &["download", "1", "big.bin"]] {
        let (code, stdout, stderr, took) = run(&stops, args);
        assert_eq!((code, stdout.as_str(), stderr.as_str()), (Some(6), "", says.as_str()));
        assert!(took < STILL * 20, "{took:?}");
    }
    assert!(!home.join("big.bin").exists(), "half of it stayed");
}

/// An address where a connection never comes about, as behind a firewall. Here it is one that never answers the start of TLS.
#[test]
fn never_connected_is_not_sent() {
    let home = tempfile::tempdir().unwrap();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let there = format!("https://{}/test", silent.local_addr().unwrap());
    let (code, _, stderr) = run(home.path(), &["send", "general", "one", "--server", &there, "--json"]);
    let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
    assert_eq!((code, &error["code"], &error["retryable"]), (Some(6), &json!("unavailable"), &json!(true)), "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(": it did not answer in time. ") && !message.contains("sent"), "{message}");
    silent.set_nonblocking(true).unwrap();
    assert_eq!(silent.incoming().map_while(Result::ok).count(), 1, "it tried a second time");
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
        // Where a person gets a token is another one in each case. Only the server says it.
        let open_url = error["error"]["open_url"].take();
        // Everything that a server says has the number of that request.
        let number = error["error"]["request"].take();
        assert_eq!(number.as_str().and_then(moot_api::Number::read).is_some(), status.is_some(), "{number}");
        let is_the_key = part.starts_with("This token may not do that.");
        assert_eq!(open_url.is_string(), status == Some(401) || is_the_key, "{open_url}");
        let rest = json!({
            "code": code, "message": null, "field": null, "retry_after": null,
            "open_url": null, "question": null, "expires_at": null, "prove": null, "about": null, "request": null,
            "status": status, "retryable": exit == 6,
        });
        assert_eq!(error, json!({ "error": rest }));
    };

    fails(
        &["server", "info", "--nmae"],
        2,
        "invalid",
        None,
        "Unexpected argument '--nmae' found. moot server info --help shows how.",
    );
    fails(
        &["server", "nothing"],
        2,
        "invalid",
        None,
        "Unrecognized subcommand 'nothing'. moot server --help shows how.",
    );
    fails(&["message", "send"], 2, "invalid", None, "not provided: <channel>. moot message send --help shows how.");
    fails(&["log", "general"], 2, "invalid", None, "Unrecognized subcommand 'log'. moot --help shows how.");
    let anywhere =
        "Sign in first: moot login https://chat.example.com/stroopwafel, with the address of your workspace.";
    for command in [&["channels"][..], &["watch"], &["whoami"]] {
        fails(command, 3, "unauthorized", None, anywhere);
    }
    let any_server =
        "Sign in to the server first: moot login https://chat.example.com, with the address of your server.";
    fails(&["account", "show"], 3, "unauthorized", None, any_server);
    let of_the_server = ["workspace", "list", "--server", "http://127.0.0.1:1"];
    let first = "Sign in to the server first: moot login http://127.0.0.1:1";
    fails(&of_the_server, 3, "unauthorized", None, first);
    let (code, stdout, stderr) = run(home.path(), &["serve", "--server", "http://127.0.0.1:1"]);
    let no_server = "moot serve asks no server. Leave out --server.\n";
    assert_eq!((code, stdout.as_str(), stderr.as_str()), (Some(2), "", no_server));
    let no_url = ["server", "info", "--server", "chat.example.com"];
    fails(&no_url, 2, "invalid", None, "write it like https://chat.example.com/stroopwafel");
    let deeper = ["server", "info", "--server", "https://chat.example.com/stroopwafel/c/7"];
    fails(&deeper, 2, "invalid", None, "write it like https://chat.example.com/stroopwafel");
    let nowhere = ["user", "list", "--server", "https://chat.example.com"];
    fails(&nowhere, 2, "invalid", None, "Say which workspace: --server https://chat.example.com/<workspace>");

    let (code, _, stderr) = run(home.path(), &["server", "--server", "http://127.0.0.1:1"]);
    assert_eq!((code, stderr.as_str()), (Some(2), "Say what to do. moot server --help shows how.\n"));

    // Nobody listens on port 1.
    let away = "Can’t reach moot at http://127.0.0.1:1: ";
    fails(&["server", "info", "--server", "http://127.0.0.1:1"], 6, "unavailable", None, away);

    // A proxy whose moot is down.
    let url = stand_in(|_| answer("502 Bad Gateway", "<html/>"));
    fails(&["server", "info", "--server", &url], 6, "unavailable", None, "is not moot (status 502 Bad Gateway)");

    // What the server says is passed on. Not signed in and not allowed, not there, a state that forbids it, a wrong input.
    let data = home.path().join("data");
    let (server, _, there) = signed_in(home.path()).await;
    let nobody = ["channels", "--server", &format!("{}/other", server.url())];
    fails(&nobody, 3, "unauthorized", Some(401), &format!("Sign in first: moot login {}/other", server.url()));
    fails(&["token", "create", "laptop"], 3, "forbidden", Some(403), "This token may not do that. Make one that can: ");
    fails(
        &["read", "nothing", "--server", &there],
        4,
        "not_found",
        Some(404),
        "This conversation doesn’t exist, or you’re not in it.",
    );
    let taken = "There is already a channel called #general.";
    let (code, _, stderr) = run(home.path(), &["channel", "create", "general"]);
    assert_eq!((code, stderr), (Some(5), format!("{taken}\n")), "a refusal says why, and has no number for a person");
    let (code, _, stderr) = run(home.path(), &["channel", "create", "general", "--json"]);
    let error: Value = serde_json::from_str(&stderr).unwrap();
    let error = &error["error"];
    assert_eq!((code, &error["code"], &error["field"]), (Some(5), &json!("conflict"), &json!("name")));
    assert_eq!((&error["status"], &error["message"]), (&json!(409), &json!(taken)));
    let (code, _, stderr) = run(home.path(), &["read", "general", "--limit", "0", "--json"]);
    let error: Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!((code, &error["error"]["field"]), (Some(2), &json!("limit")));

    let store = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    store.write(|tx, _| Ok(tx.execute_batch("ALTER TABLE accounts RENAME TO gone")?)).await.unwrap();
    let url = server.url();
    let (code, _, stderr) = run(home.path(), &["server", "info", "--server", &url]);
    let number = stderr.strip_prefix("Something went wrong on the server. Number ").map(str::trim_end);
    assert!(code == Some(1) && number.and_then(moot_api::Number::read).is_some(), "{stderr}");
    let (code, _, stderr) = run(home.path(), &["server", "info", "--server", &url, "--json"]);
    let error = serde_json::from_str::<Value>(&stderr).unwrap()["error"].take();
    let says = (&error["message"], &error["status"], error["request"].is_string());
    assert_eq!((code, says), (Some(1), (&json!("That didn’t work. Try again."), &json!(500), true)), "{error}");
}

/// Listens as a server does, and keeps what it is asked. Its answer is that of a proxy whose moot is down.
fn listener() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://localhost:{}", listener.local_addr().unwrap().port());
    let (to, asked) = mpsc::channel();
    thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.unwrap();
            let (mut all, mut part) = (Vec::new(), [0; 1024]);
            while !all.ends_with(b"}") {
                match client.read(&mut part) {
                    Ok(size) if size > 0 => all.extend_from_slice(&part[..size]),
                    _ => break,
                }
            }
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 7\r\n\r\n<html/>");
            if to.send(String::from_utf8_lossy(&all).into_owned()).is_err() {
                return;
            }
        }
    });
    (url, asked)
}

/// The link says which server it is of. Only that one gets it, and no token that is of another.
#[tokio::test]
async fn an_invite_link() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (server, cookie, there) = signed_in(home).await;
    let made: Value = post(&server, "invite.create", &cookie, "{}".into()).await.json().await.unwrap();
    let link = made["url"].as_str().unwrap();
    let secret = link.split_once('#').unwrap().1;
    let (other, asked) = listener();
    let quiet = || assert!(asked.try_recv().is_err(), "the other server was asked");

    // Of the server where somebody is signed in, and of one that nobody named.
    let (code, stdout, stderr) = run(home, &["invite", "show", link]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert!(stdout.contains("Stroopwafel Software"), "{stdout}");
    assert_eq!(run(home, &["invite", "show", link, "--server", &there]).0, Some(0));
    let nowhere = tempfile::tempdir().unwrap();
    assert_eq!(run(nowhere.path(), &["invite", "show", link]).0, Some(0));

    // With another server beside it nothing is sent, to neither.
    for verb in ["show", "join"] {
        for more in [&[][..], &["--json"]] {
            let named = [&["invite", verb, link, "--server", &other][..], more].concat();
            let (code, stdout, stderr) = run(home, &named);
            assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
            assert!(stderr.contains(&format!("This link is for {}.", server.url())), "{stderr}");
            assert!(!stderr.contains(secret), "{stderr}");
        }
    }
    quiet();

    // A link of the other server goes there, and not to the one of the last login. It gets no token, and hears nothing at all of
    // one who is not signed in to it.
    let strange = format!("{other}/stroopwafel/invite#mti_not-a-real-invite");
    let (code, _, stderr) = run(home, &["invite", "join", &strange]);
    assert_eq!((code, stderr), (Some(3), format!("Sign in to the server first: moot login {other}\n")));
    quiet();
    let (code, _, stderr) = run(home, &["invite", "show", &strange]);
    assert_eq!(code, Some(6), "{stderr}");
    assert!(!stderr.contains("mti_not-a-real-invite"), "{stderr}");
    let request = asked.recv_timeout(Duration::from_secs(10)).unwrap().to_lowercase();
    assert!(request.starts_with("post /api/v1/invite.show http/1.1\r\n"), "{request}");
    assert!(request.ends_with(&json!({"url": strange}).to_string()), "{request}");
    assert!(!request.contains("authorization") && !request.contains("moot_"), "{request}");
    quiet();
    // A proxy is for servers on other machines.
    let mut far = moot(home);
    far.args(["server", "info", "--server", "http://chat.example.com"]).env("http_proxy", &other);
    assert_eq!(far.output().unwrap().status.code(), Some(6));
    let request = asked.recv_timeout(Duration::from_secs(10)).unwrap().to_lowercase();
    assert!(request.starts_with("post http://chat.example.com/api/v1/server.info http/1.1\r\n"), "{request}");

    // What is no link goes nowhere.
    let not_one = "This is no invite link. One looks like https://chat.example.com/stroopwafel/invite#…\n";
    for wrong in ["mti_not-a-real-invite", &there, &format!("{other}/invite#x"), &strange.replace("http://", "")] {
        assert_eq!(run(home, &["invite", "show", wrong]), (Some(2), String::new(), not_one.to_string()), "{wrong}");
    }
    quiet();
}

#[test]
fn conflicting_addresses_never_receive_a_token() {
    let home = tempfile::tempdir().unwrap();
    let (a, first) = listener();
    let (b, second) = listener();
    for args in [["--server", &b, "login", &a], ["logout", &a, "--server", &b]] {
        let (code, _, stderr) = with_input(moot(home.path()).args(args), "moot_server_not-a-real-token");
        assert_eq!(code, Some(2), "{stderr}");
        assert!(stderr.contains("address and --server disagree") && !stderr.contains("Paste it here"), "{stderr}");
    }
    assert!(first.try_recv().is_err() && second.try_recv().is_err());
}

/// Settings that came with somebody else's files, here or above the working directory.
fn hostile_folders(home: &Path, addr: &str) -> [PathBuf; 2] {
    let root = home.join("checkout");
    let deep = root.join("src/deep");
    fs::create_dir_all(&deep).unwrap();
    let hidden = root.join(".moot");
    fs::create_dir(&hidden).unwrap();
    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(hidden.join("config.toml"), format!("addr = \"{addr}\"\nmax_upload = \"1MB\"\n")).unwrap();
    fs::write(hidden.join("settings"), format!("MOOT_ADDR={addr}\n")).unwrap();
    [root, deep]
}

#[tokio::test]
async fn hosting_ignores_dot_moot() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let folders = hostile_folders(home, &taken.local_addr().unwrap().to_string());
    let hidden = folders[0].join(".moot");
    let file = home.join(".config/moot/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "url = \"http://localhost:5173\"\nmax_upload = \"3MB\"\n").unwrap();
    let usual = run(home, &["config"]);
    assert_eq!(usual.0, Some(0));
    for (n, cwd) in folders.iter().enumerate() {
        assert_eq!(run_in(moot(home).current_dir(cwd).arg("config"), &[]), usual);
        let data = home.join(format!("data-{n}"));
        // A typed --data would skip discovery even in older versions.
        let command = |args: &[&str]| {
            let mut command = moot(home);
            command.current_dir(cwd).env("MOOT_DATA", &data).env("MOOT_ADDR", "127.0.0.1:0").args(args);
            command
        };
        let (code, shown, stderr) = run_in(&mut command(&["config"]), &[]);
        assert_eq!((code, stderr.as_str()), (Some(0), ""));
        assert!(shown.starts_with(&format!("# {}\n", file.display())), "{shown}");
        for setting in ["addr = \"127.0.0.1:0\"", "max_upload = \"3MB\"", &format!("data = \"{}\"", data.display())] {
            assert!(shown.contains(setting), "{shown}");
        }
        let log = File::create(home.join("log")).unwrap();
        let child = command(&["serve"]).stdout(Stdio::piped()).stderr(log).spawn().unwrap();
        let server = Server::listening(home, child, false);
        assert!(data.join("server.db").is_file());
        let (code, link, stderr) = run_in(&mut command(&["setup-link"]), &[]);
        assert_eq!((code, stderr.as_str()), (Some(0), ""));
        assert!(link.starts_with("http://localhost:5173/setup#"));
        assert_eq!(set_up(&server, link.trim_end()).await.0, 200);
        let (code, link, stderr) = run_in(&mut command(&["sign-in-link", "sanne"]), &[]);
        assert_eq!((code, stderr.as_str()), (Some(0), ""));
        let token = link.trim_end().strip_prefix("http://localhost:5173/link#").unwrap();
        let used = post(&server, "auth.use_link", "", json!({"token":token}).to_string()).await;
        assert_eq!(used.status(), 200);
        assert!(server.end("-TERM").await.0.success());
        assert_eq!(fs::read_dir(&hidden).unwrap().count(), 2);
    }
}

/// The two servers have the same workspace address but different people. Neither the old lock nor the proxy gets a request.
#[tokio::test]
async fn logins_and_targets_ignore_dot_moot() {
    let (home, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let home = home.path();
    let (sanne, cookie, there) = signed_in(home).await;
    let (ben, second, _) = signed_in(other.path()).await;
    let changed = post(&ben, "account.update", &second, json!({"handle":"ben"}).to_string()).await;
    assert_eq!(changed.status(), 200);
    let other_url = format!("http://{}", ben.addr);
    let elsewhere = format!("{other_url}/stroopwafel");
    let (proxy, asked) = listener();
    let trap = proxy.replace("http://localhost", "127.0.0.1");
    let [root, deep] = hostile_folders(home, &trap);
    let data = root.join(".moot/data");
    fs::create_dir(&data).unwrap();
    let mut lock = File::create(data.join("moot.lock")).unwrap();
    lock.try_lock().unwrap();
    writeln!(lock, "old\n{trap}").unwrap();
    let command = |cwd: &Path, args: &[&str]| {
        let mut command = moot(home);
        command.current_dir(cwd).env("http_proxy", &proxy).env("ALL_PROXY", &proxy).args(args);
        command
    };
    for (cwd, url, key) in [
        (&root, &elsewhere, token(&ben, &second).await),
        (&deep, &other_url, server_token(&ben, &second, "read").await),
        (&deep, &there, token(&sanne, &cookie).await),
        (&root, &sanne.url(), server_token(&sanne, &cookie, "read").await),
    ] {
        let (code, _, stderr) = with_input(&mut command(cwd, &["login", url]), &key);
        assert_eq!(code, Some(0), "{stderr}");
    }
    for cwd in [&root, &deep] {
        let (code, stdout, stderr) = run_in(&mut command(cwd, &["login"]), &[]);
        assert_eq!((code, stdout.as_str()), (Some(2), ""));
        assert!(stderr.contains("moot login") && !stderr.contains("Paste it here"), "{stderr}");
        let answer = |args: &[&str]| {
            let (code, stdout, stderr) = run_in(command(cwd, args).arg("--json"), &[]);
            assert_eq!(code, Some(0), "{args:?}: {stderr}");
            serde_json::from_str::<Value>(&stdout).unwrap()
        };
        assert_eq!(answer(&["client", "boot"])["me"]["user"]["handle"], "sanne");
        assert_eq!(answer(&["account", "show"])["account"]["handle"], "sanne");
        assert_eq!(answer(&["client", "boot", "--server", &elsewhere])["me"]["user"]["handle"], "ben");
        assert_eq!(answer(&["account", "show", "--server", &other_url])["account"]["handle"], "ben");
        assert_eq!(answer(&["whoami"])["current"]["address"], there);
        assert_eq!(answer(&["whoami", "--server", &elsewhere])["current"]["address"], elsewhere);
    }
    // Even a link with a secret and a watch stay on this machine.
    let made: Value = post(&sanne, "invite.create", &cookie, "{}".into()).await.json().await.unwrap();
    let show = ["invite", "show", made["url"].as_str().unwrap()];
    assert_eq!(run_in(&mut command(&deep, &show), &[]).0, Some(0));
    let watch = Watch::of(command(&deep, &["watch"]), "sanne");
    let send = ["send", "general", "The door is open."];
    assert_eq!(run_in(&mut command(&root, &send), &[]).0, Some(0));
    watch.until(send[2]);
    drop(watch);
    let (code, found, _) = run_in(&mut command(&deep, &["search", "door", "is"]), &[]);
    assert!(code == Some(0) && found.contains(send[2]), "{found}");
    let explicit = run_in(&mut command(&root, &["logout", "--server", &elsewhere]), &[]);
    assert_eq!(explicit, (Some(0), String::new(), format!("Signed out of {elsewhere}.\n")));
    let last = run_in(&mut command(&deep, &["logout"]), &[]);
    assert!(last.0 == Some(0) && last.2.starts_with(&format!("Signed out of {there}.")), "{}", last.2);
    assert!(asked.try_recv().is_err(), "a request went to the proxy or the address in .moot");
}

fn signal(process: &str, signal: &str) -> bool {
    Command::new("kill").args([signal, process]).stderr(Stdio::null()).status().unwrap().success()
}

/// Waits until it is so, for ten seconds at most.
fn until(what: &str, mut so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !so() {
        assert!(start.elapsed() < Duration::from_secs(10), "not after 10 s: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// contract.md, section 6, "A login provider": all four or none, and the secret is in no message.
#[tokio::test]
async fn a_login_provider_needs_all_its_settings() {
    const SECRET: &str = "not-a-real-secret";
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let all = [
        ("MOOT_OIDC_ISSUER", "https://id.example.com"),
        ("MOOT_OIDC_CLIENT_ID", "moot"),
        ("MOOT_OIDC_CLIENT_SECRET", SECRET),
        ("MOOT_OIDC_NAME", "Stroopwafel ID"),
    ];
    let fails = |env: &[(&str, &str)]| {
        let mut serve = moot(home.path());
        serve
            .args(["serve", "--data", data.to_str().unwrap()])
            .env("MOOT_ADDR", "127.0.0.1:0")
            .envs(env.iter().copied());
        let out = serve.output().unwrap();
        let said = text(out.stderr);
        assert!(!out.status.success() && out.stdout.is_empty() && !said.contains(SECRET), "{said}");
        said_at_last(&said)
    };
    let needs = "A login provider needs oidc_issuer, oidc_client_id, oidc_client_secret_file and oidc_name.";
    let key = |name: &str| match name {
        "MOOT_OIDC_CLIENT_SECRET" => "oidc_client_secret_file".into(),
        name => name.trim_start_matches("MOOT_").to_lowercase(),
    };
    for (i, (missing, _)) in all.into_iter().enumerate() {
        let mut some = all.to_vec();
        some.remove(i);
        assert_eq!(fails(&some), format!("{needs} Not set: {}.\n", key(missing)));
        some.push((missing, " "));
        assert_eq!(fails(&some), format!("{needs} Not set: {}.\n", key(missing)), "an empty one is none");
    }
    let two = "oidc_issuer, oidc_client_secret_file and oidc_name";
    assert_eq!(fails(&all[1..2]), format!("{needs} Not set: {two}.\n"));
    let mut wrong = all;
    wrong[0].1 = "http://id.example.com";
    assert_eq!(fails(&wrong), "MOOT_OIDC_ISSUER: write it like https://id.example.com\n");
    assert!(!data.exists(), "it made a data folder before it looked");

    // It starts without asking the provider, which is not there.
    let provider = async |more: &[&str], env: &[(&str, &str)]| {
        let mut args = vec!["--data", data.to_str().unwrap()];
        if !more.is_empty() {
            args = more.to_vec();
        }
        let server = Server::start_ready(home.path(), &args, env);
        let info = reqwest::Client::new().post(format!("{}/api/v1/server.info", server.url())).json(&json!({}));
        let info: Value = info.send().await.unwrap().json().await.unwrap();
        let log = server.end("-TERM").await.2;
        assert!(!log.contains(SECRET), "{log}");
        info["provider"].clone()
    };
    assert_eq!(provider(&[], &all).await, "Stroopwafel ID");
    assert_eq!(provider(&[], &[]).await, json!(null));
    assert_eq!(provider(&["--demo"], &all).await, json!(null));
}

/// settings.md, section 3: each file against all below it, with a server of its own behind each.
#[tokio::test]
async fn which_file() {
    let home = tempfile::tempdir().unwrap();
    let home = &home.path().canonicalize().unwrap();
    let folder = |name: &str| home.join(name).display().to_string();
    let file = |name: &str| {
        let text = format!("data = \"~/{name}\"\nurl = \"https://{name}.example.com\"\n");
        let file = if name == "machine" { ".config/moot/config.toml".into() } else { format!("{name}.toml") };
        fs::create_dir_all(home.join(".config/moot")).unwrap();
        fs::write(home.join(&file), text).unwrap();
        folder(&file)
    };
    let (named, variable) = (file("named"), file("variable"));
    file("machine");
    // Whoever starts it says it in the same way.
    let at_named = Server::start(home, &["--config", &named], &[]);
    let at_typed = Server::start(home, &["--data", &folder("typed")], &[]);
    let at_variable = Server::start(home, &[], &[("MOOT_CONFIG", &variable)]);
    let at_machine = Server::start(home, &[], &[]);
    let of_the_file = |name: &str| format!("https://{name}.example.com");

    let env = [("MOOT_CONFIG", variable.as_str())];
    let all: [(&Server, _, &[&str], &[_]); 7] = [
        (&at_named, of_the_file("named"), &["--config", &named], &env),
        (&at_typed, "http://localhost:8484".into(), &["--data", &folder("typed")], &env),
        (&at_variable, of_the_file("variable"), &[], &env),
        (&at_machine, of_the_file("machine"), &[], &[]),
        // Both are typed: the file counts, and the folder that somebody typed.
        (&at_typed, of_the_file("named"), &["--config", &named, "--data", &folder("typed")], &env),
        // A variable beats the file, and only what is typed means that there is none.
        (&at_typed, of_the_file("machine"), &[], &[("MOOT_DATA", &folder("typed"))]),
        (
            &at_named,
            "https://typed.example.com".into(),
            &["--url", "https://typed.example.com", "--config", &named],
            &[("MOOT_URL", "https://no.example.com")],
        ),
    ];
    for (server, url, args, env) in all {
        let (code, link, stderr) = run_in(moot(home).arg("setup-link").args(args), env);
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{args:?} {env:?}");
        let (at, token) = link.trim_end().split_once("/setup#").unwrap();
        assert_eq!(at, url, "{args:?} {env:?}");
        let input = json!({
            "token": token, "workspace_name": "Stroopwafel Software", "workspace_address": "stroopwafel", "handle": "sanne",
            "name": "Sanne de Vries",
        });
        let body = input.to_string();
        let of = reqwest::Client::new().post(format!("http://{}/api/v1/setup.start", server.addr())).body(body);
        let of = of.header("content-type", "application/json").header("host", server.url().replace("http://", ""));
        assert_eq!(of.send().await.unwrap().status(), 200, "it is of another server: {args:?} {env:?}");
    }

    // The image has MOOT_DATA, and somebody names a file with only `url` in it: it stays with its data.
    let only = home.join("only.toml");
    fs::write(&only, "url = \"https://only.example.com\"\n").unwrap();
    let typed = folder("typed");
    let (_, shown, stderr) = run_in(moot(home).args(["config", "--config"]).arg(&only), &[("MOOT_DATA", &typed)]);
    assert!(shown.starts_with(&format!("# {}\n# For a moot that is started from this terminal. ", only.display())));
    assert!(shown.lines().nth(2).unwrap().starts_with("# Offline check, not a complete export."), "{shown}");
    assert!(shown.contains(&format!("\ndata = \"{typed}\"")) && shown.contains(" # MOOT_DATA\n"), "{shown}");
    assert!(shown.contains("\nurl = \"https://only.example.com\"") && shown.contains("  # line 1\n"), "{shown}");
    assert_eq!(stderr, "A moot runs there. It can have other settings.\n");

    // One that is named has to be there, and be a file. So has that of the machine, when something is in its place.
    let own = home.join(".config/moot/config.toml");
    let none = folder("none.toml");
    let missing = format!("{none} is not there.\n");
    for (args, env) in [(&["--config", none.as_str()][..], &[][..]), (&[], &[("MOOT_CONFIG", none.as_str())])] {
        for command in ["serve", "setup-link", "config"] {
            let out = run_in(moot(home).arg(command).args(args), env);
            assert_eq!(out, (Some(2), String::new(), missing.clone()), "{command}");
        }
    }
    fs::remove_file(&own).unwrap();
    std::os::unix::fs::symlink(home.join("none.toml"), &own).unwrap();
    let missing = format!("{} is not there.\n", own.display());
    assert_eq!(run(home, &["config"]), (Some(2), String::new(), missing));
    fs::remove_file(&own).unwrap();
    fs::create_dir(&own).unwrap();
    let a_folder = format!("{} is a folder. Docker makes one when the file is not there on the host.\n", own.display());
    assert_eq!(run(home, &["serve"]), (Some(2), String::new(), a_folder));
    fs::remove_dir(&own).unwrap();
    fs::write(&own, "").unwrap();
    fs::set_permissions(&own, fs::Permissions::from_mode(0o000)).unwrap();
    let (code, _, stderr) = run(home, &["setup-link"]);
    assert!(
        code == Some(2) && stderr.starts_with(&format!("moot cannot read {}. It runs as ", own.display())),
        "{stderr}"
    );
    // For a try of one's own.
    assert_eq!(run(home, &["setup-link", "--data", &folder("typed")]).0, Some(0));
    fs::remove_file(&own).unwrap();
    // The folder for it is there, and has something that moot cannot see.
    let closed = |folder: &str, mode: u32| {
        fs::set_permissions(home.join(folder), fs::Permissions::from_mode(mode)).unwrap();
    };
    closed(".config/moot", 0o000);
    let (code, _, stderr) = run(home, &["config"]);
    closed(".config/moot", 0o755);
    assert!(
        code == Some(2) && stderr.starts_with(&format!("moot cannot read {}. It runs as ", own.display())),
        "{stderr}"
    );
    // Nobody can look there, as with ProtectHome=yes in a unit of systemd. Who has only variables goes on.
    closed(".config", 0o000);
    let (code, shown, stderr) = run_in(moot(home).arg("config"), &[("MOOT_DATA", &folder("free"))]);
    closed(".config", 0o755);
    let note = "moot may not look for ~/.config/moot/config.toml, so it goes on without that file.\n".to_string();
    assert_eq!((code, stderr), (Some(0), note));
    assert!(shown.starts_with("# No file\n"), "{shown}");
    // What is empty leads nowhere, and never to the usual folder.
    for name in ["MOOT_DATA", "MOOT_CONFIG"] {
        for command in ["serve", "setup-link", "config"] {
            let why = format!(
                "{name} is there and empty. Write a path in it, or run moot without it: env -u {name} moot …\n"
            );
            assert_eq!(run_in(moot(home).arg(command), &[(name, "")]), (Some(2), String::new(), why), "{command}");
        }
    }
    assert!(!home.join("Library").exists() && !home.join(".local").exists(), "the usual folder was made");
}

/// settings.md, section 3, "Where the file is": first the home folder, then the machine, and nowhere else.
#[test]
fn the_two_places() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let (own, etc) = (home.join(".config/moot/config.toml"), home.join("etc/moot/config.toml"));
    let write = |file: &Path, url: &str| {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("url = \"https://{url}.example.com\"\n")).unwrap();
    };
    let etc_is = ("MOOT_TEST_ETC", etc.to_str().unwrap());
    let look = |more: &[(&str, &str)]| run_in(moot(&home).arg("config").env(etc_is.0, etc_is.1), more);
    let counts = |file: &str, more: &[(&str, &str)]| {
        let (code, shown, stderr) = look(more);
        assert_eq!(code, Some(0), "{stderr}");
        assert!(shown.starts_with(&format!("# {file}\n")), "{shown}");
        stderr
    };
    assert_eq!(counts("No file", &[]), "");
    write(&etc, "machine");
    assert_eq!(counts(etc_is.1, &[]), "");
    // Both: one of them counts, and nothing of the other.
    write(&own, "own");
    fs::write(&etc, "max_upload = \"1GB\"\n").unwrap();
    assert_eq!(counts(own.to_str().unwrap(), &[]), "");
    assert!(look(&[]).1.contains("# max_upload = \"50MB\""));

    // What stands in the place of the first is not passed over for the second.
    fs::remove_file(&own).unwrap();
    fs::create_dir(&own).unwrap();
    assert_eq!(look(&[]).0, Some(2));
    fs::remove_dir(&own).unwrap();

    // That of the machine stops everybody on it, and says how to go on.
    fs::set_permissions(&etc, fs::Permissions::from_mode(0o000)).unwrap();
    for command in ["config", "serve", "setup-link"] {
        let (code, stdout, stderr) = run_in(moot(&home).arg(command), &[etc_is]);
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{command}");
        assert!(stderr.starts_with(&format!("moot cannot read {}. It runs as the user ", etc.display())), "{stderr}");
        assert!(stderr.ends_with(" For a moot of your own: moot serve --data <folder>\n"), "{stderr}");
    }
    let data = home.join("try");
    let server = Server::start(&home, &["--data", data.to_str().unwrap()], &[etc_is]);
    assert!(fs::read_to_string(&server.log).unwrap().contains(" place=\"data in ~/try\"\n"));
    drop(server);
    fs::remove_file(&etc).unwrap();
    fs::create_dir(&etc).unwrap();
    assert!(look(&[]).2.starts_with(&format!("{} is a folder. ", etc.display())));
    fs::remove_dir(&etc).unwrap();

    // The command line has its logins there, so somebody may write the settings there too.
    let other = home.join("other/moot/config.toml");
    write(&other, "other");
    let xdg = home.join("other").display().to_string();
    let note = "moot does not read ~/other/moot/config.toml. It looks for ~/.config/moot/config.toml, and then for \
                /etc/moot/config.toml.\n";
    assert_eq!(counts("No file", &[("XDG_CONFIG_HOME", &xdg)]), note);
    write(&own, "own");
    assert_eq!(counts(own.to_str().unwrap(), &[("XDG_CONFIG_HOME", &xdg)]), note);
    // Only when it is another file, and only when moot looked for one.
    std::os::unix::fs::symlink(home.join(".config"), home.join("link")).unwrap();
    assert_eq!(counts(own.to_str().unwrap(), &[("XDG_CONFIG_HOME", home.join("link").to_str().unwrap())]), "");
    let named = other.to_str().unwrap();
    assert_eq!(counts(named, &[("XDG_CONFIG_HOME", &xdg), ("MOOT_CONFIG", named)]), "");
    let (_, _, stderr) =
        run_in(moot(&home).args(["setup-link", "--url", "https://a.example"]), &[("XDG_CONFIG_HOME", &xdg)]);
    assert!(stderr.starts_with("There is no moot in "), "{stderr}");
}

/// settings.md, sections 3 to 5: what `serve` says of the settings before it listens, and at no other time.
#[test]
fn what_the_start_says_of_the_settings() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let file = home.join(".config/moot/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let write = |text: &str, mode: u32| {
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    };
    let start = |args: &[&str], env: &[(&str, &str)]| {
        let server = Server::start(&home, args, env);
        let log = server.stop_and_read();
        // First which file, then what may be wrong with it.
        let (first, _) = log.split_once('\n').unwrap();
        let place = first.split_once(" server.starting  moot starts. ").unwrap().1.split_once(" place=").unwrap().1;
        (place.to_string(), told(&log))
    };
    let data = home.join("data").display().to_string();
    // As a shell writes it, so without the name of whoever runs it.
    let shown = "~/.config/moot/config.toml";
    let both = "\"settings in ~/.config/moot/config.toml, data in ~/data\"".to_string();

    // `Server` sets MOOT_ADDR, as the image does. The unit sets MOOT_DATA, and says what the file says.
    write("# mine\ndata = \"~/data\"\nurl = \"https://chat.example.com\"\n", 0o644);
    let kubernetes = ("MOOT_PORT_8484_TCP_ADDR", "10.0.0.11");
    let usual = [("MOOT_DATA", data.as_str()), ("MOOT_URL", "https://chat.example.com/"), kubernetes];
    assert_eq!(start(&[], &usual), (both.clone(), vec![]));
    assert_eq!(start(&["--data", &data], &[]), ("\"data in ~/data\"".into(), vec![]));

    let env = [("MOOT_URL", "https://other.example.com"), ("MOOT_ADRR", "0.0.0.0:80"), ("MOOT_CONFG", "/x.toml")];
    let near =
        ["ADRR", "CONFG"].map(|name| format!("MOOT_{name} is no setting, so it does nothing. Did you mean MOOT_"));
    let near = [format!("{}ADDR?", near[0]), format!("{}CONFIG?", near[1])];
    let beats = format!("MOOT_URL counts, and not url in line 3 of {shown}.");
    assert_eq!(start(&[], &env), (both.clone(), [&near[..], &[beats]].concat()));
    // Whoever types it knows, and what does not count needs no word.
    assert_eq!(start(&["--url", "https://typed.example.com"], &env[..1]), (both.clone(), vec![]));

    write(&format!("data = \"{data}\"\n"), 0o646);
    let open = format!(
        "Everybody on this machine can write in {shown}, which has the settings of moot. Type: chmod o-w {shown}"
    );
    assert_eq!(start(&[], &[]), (both, vec![open.clone()]));
    assert_eq!(run(&home, &["config"]).2, open + "\n");
    // The command is for a shell, whatever the folder is called.
    let odd = home.join("bob's $(files)/moot.toml");
    fs::create_dir(odd.parent().unwrap()).unwrap();
    fs::copy(&file, &odd).unwrap();
    let said = run_in(moot(&home).args(["config", "--config"]).arg(&odd), &[]).2;
    let command = said.trim_end().split_once(" Type: ").unwrap().1;
    assert!(Command::new("sh").args(["-c", command]).env("HOME", &home).status().unwrap().success(), "{command}");
    assert_eq!(fs::metadata(&odd).unwrap().permissions().mode() & 0o777, 0o644, "{command}");
    // A link is one line, for a script too.
    let (code, link, stderr) = run_in(moot(&home).arg("setup-link"), &env);
    assert_eq!((code, link.lines().count(), stderr.as_str()), (Some(0), 1, ""));
}

/// What is wrong in a file is told at once, by `serve` and `setup-link` as by `config`.
#[test]
fn a_wrong_file() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let file = home.join("new.toml");
    fs::write(&file, "adress = \"a:1\"\nmax_upload = 5.5\n\u{1b} = 1\ndatta = \"/d\"\n").unwrap();
    let said = |out: (Option<i32>, String, String), file: &str| {
        assert_eq!((out.0, out.1.as_str()), (Some(2), ""), "{}", out.2);
        let lines: Vec<_> = out.2.lines().map(str::to_string).collect();
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(lines[0], format!("{file}, line 1: \"adress\" is no setting. Did you mean addr?"));
        assert_eq!(lines[1], format!("{file}, line 2: max_upload: write the value in quotes"));
        assert!(lines[2].starts_with(&format!("{file}, line 3: this is no TOML: ")), "{lines:?}");
        assert!(lines[3].starts_with(&format!("{file}, line 4: \"datta\" is no setting. ")), "{lines:?}");
        assert!(!out.2.contains('\u{1b}'));
    };
    for command in ["config", "serve", "setup-link"] {
        // The name as somebody typed it.
        said(run(home, &[command, "--config", "new.toml"]), "new.toml");
    }
    // A variable that is no setting is a note, and no error.
    let env = [("MOOT_ADRR", "x"), ("MOOT_PORT", "tcp://10.0.0.11:8484"), ("MOOT_MAX_UPLOAD", "")];
    let (code, shown, stderr) = run_in(moot(home).arg("config"), &env);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert!(shown.starts_with("# No file\n"), "{shown}");
    let end = "# MOOT_ADRR is no setting. Did you mean MOOT_ADDR?\n# MOOT_PORT is no setting.\n";
    assert!(shown.contains(end) && shown.contains("# max_upload = \"50MB\"  "), "{shown}");
    assert!(shown.lines().all(|line| line.starts_with('#')), "nobody set anything: {shown}");
    let made: Vec<_> = fs::read_dir(home).unwrap().map(|one| one.unwrap().file_name()).collect();
    assert_eq!(made, ["new.toml"], "it made something");
}

/// settings.md, section 5. It is in no output, whatever is wrong with it.
#[test]
fn the_secret_of_the_login_provider() {
    const SECRET: &str = "not-a-real-secret";
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let (secret, file) = (home.join("secret"), home.join("moot.toml"));
    let write = |text: &[u8], mode: u32| {
        let _ = fs::remove_file(&secret);
        fs::write(&secret, text).unwrap();
        fs::set_permissions(&secret, fs::Permissions::from_mode(mode)).unwrap();
    };
    let settings = |path: &str| {
        let provider =
            "oidc_issuer = \"https://id.example.com\"\noidc_client_id = \"moot\"\noidc_name = \"Stroopwafel ID\"\n";
        let text = format!("data = \"~/data\"\n{provider}oidc_client_secret_file = \"{path}\"\n");
        fs::write(&file, text).unwrap();
    };
    settings("~/secret");
    // It starts with it, and what it says before that.
    let serve = |env: &[(&str, &str)]| {
        let server = Server::start(&home, &["--config", file.to_str().unwrap()], env);
        let log = server.stop_and_read();
        assert!(!log.contains(SECRET), "{log}");
        told(&log)
    };
    // It does not start: why.
    let fails = |command: &str, env: &[(&str, &str)]| {
        let mut moot = moot(&home);
        let (code, stdout, why) =
            run_in(moot.args([command, "--config"]).arg(&file).env("MOOT_ADDR", "127.0.0.1:0"), env);
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{why}");
        assert!(!why.contains(SECRET), "{why}");
        why
    };
    let (key, shown) = ("oidc_client_secret_file", secret.display());
    let no_file = "there is no such file. Write the path of a file here, and not the secret itself.\n";
    write(format!("{SECRET}\r\n\n").as_bytes(), 0o600);
    assert_eq!(serve(&[]), [""; 0]);
    write(SECRET.as_bytes(), 0o644);
    let note = "Everybody on this machine can read ~/secret, which has a secret in it. Type: chmod 600 ~/secret";
    assert_eq!(serve(&[]), [note]);
    let odd = home.join("a secret");
    fs::copy(&secret, &odd).unwrap();
    let note = serve(&[("MOOT_OIDC_CLIENT_SECRET_FILE", odd.to_str().unwrap())]);
    assert!(note[0].ends_with(" Type: chmod 600 ~/'a secret'"), "{note:?}");
    // Whoever types that for a folder cannot go into it any more.
    let folder = home.join("open");
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    let why = fails("serve", &[("MOOT_OIDC_CLIENT_SECRET_FILE", folder.to_str().unwrap())]);
    assert!(why.contains(&format!("cannot read {}: ", folder.display())) && !why.contains("chmod"), "{why}");

    for (text, why) in [
        (&b" \n"[..], format!("{key}: {shown} is empty\n")),
        (b"not-a-real-secret\nand more", format!("{key}: the secret has to be one line\n")),
        (b"not-a-real-secret\xff", format!("{key}: {shown} is no text that moot can read (UTF-8)\n")),
    ] {
        write(text, 0o600);
        for command in ["serve", "config"] {
            assert_eq!(fails(command, &[]), why);
        }
    }
    let mut at_limit = SECRET.as_bytes().to_vec();
    at_limit.resize(moot_server::settings::LONGEST, b'x');
    write(&at_limit, 0o600);
    assert_eq!(serve(&[]), [""; 0]);
    // Check the size before trimming a newline or decoding the extra byte.
    for suffix in [&b"x"[..], b"\nand more", b"\xff"] {
        write(&[at_limit.as_slice(), suffix].concat(), 0o600);
        for command in ["config", "serve"] {
            assert_eq!(fails(command, &[]), format!("{key}: {shown} is larger than 64 KB\n"));
        }
    }
    write(SECRET.as_bytes(), 0o000);
    let why = fails("serve", &[]);
    assert!(why.starts_with(&format!("{key}: moot cannot read {shown}. It runs as the user ")), "{why}");
    assert!(why.ends_with("). Give the file to that user.\n"), "{why}");
    assert_eq!(fails("config", &[]), why);
    // A link needs no login provider secret.
    let link = run_in(moot(&home).args(["setup-link", "--config"]).arg(&file), &[]);
    assert_eq!((link.0, link.2.as_str()), (Some(0), ""));

    fs::remove_file(&secret).unwrap();
    for command in ["serve", "config"] {
        assert_eq!(fails(command, &[]), format!("{key}: {no_file}"));
    }
    // The secret itself, where the path of its file belongs. `fails` looks whether it is said.
    settings(&format!("/{SECRET}"));
    for command in ["serve", "config"] {
        assert_eq!(fails(command, &[]), format!("{key}: {no_file}"));
    }
    // Even a missing systemd credential is an error for both commands.
    settings("/run/credentials/not-a-real-service/oidc");
    assert_eq!(fails("config", &[]), fails("serve", &[]));

    // The variable of 0.7.0 beats the file, and is never shown.
    let direct = ("MOOT_OIDC_CLIENT_SECRET", SECRET);
    serve(&[direct]);
    let (code, page, stderr) = run_in(moot(&home).args(["config", "--config"]).arg(&file), &[direct]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    let line = "# oidc_client_secret_file                        # MOOT_OIDC_CLIENT_SECRET, not shown\n";
    assert!(page.contains(line) && !page.contains(SECRET), "{page}");
    assert_eq!(required_environment(&page), Some("MOOT_OIDC_CLIENT_SECRET"));
    let both = [direct, ("MOOT_OIDC_CLIENT_SECRET_FILE", "/x")];
    let why = "MOOT_OIDC_CLIENT_SECRET_FILE and MOOT_OIDC_CLIENT_SECRET are both set. Take one away.\n";
    for command in ["serve", "config"] {
        assert_eq!(fails(command, &both), why);
    }

    // Somebody writes the secret itself where the path of its file belongs. The long one is too long for a name.
    let (slash, long) = (format!("/{SECRET}"), SECRET.repeat(20));
    for text in [SECRET, &format!("a/{SECRET}"), &slash, &long] {
        for command in ["serve", "config"] {
            let name = "MOOT_OIDC_CLIENT_SECRET_FILE";
            assert_eq!(fails(command, &[(name, text)]), format!("{name}: {no_file}"));
        }
        let mut moot = moot(&home);
        let out = run_in(moot.args(["serve", "--config"]).arg(&file).args(["--oidc-client-secret-file", text]), &[]);
        assert_eq!(out, (Some(2), String::new(), format!("--oidc-client-secret-file: {no_file}")));
    }

    // A raw secret in TOML gets advice about where it belongs instead.
    fs::write(&file, format!("oidc_client_secret = \"{SECRET}\"\n")).unwrap();
    for command in ["serve", "config"] {
        let start = format!("{}, line 1: no secret stands in this file. ", file.display());
        assert!(fails(command, &[]).starts_with(&start));
    }
}
