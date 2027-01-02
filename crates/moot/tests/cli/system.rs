//! What happens on the host: a kill, and the limit of open files.

use super::*;

#[tokio::test]
async fn unclean_stop() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let start = || Server::start_ready(home.path(), &["--data", data.to_str().unwrap()], &[]);
    let first = start();
    let mark = fs::read_to_string(data.join("moot.lock")).unwrap();
    assert_eq!(mark.lines().count(), 1, "only the crash marker belongs in the lock");
    let when = mark.lines().next().unwrap().split_once(' ').unwrap().1;
    let started = moot_api::Time(when.parse().unwrap());
    let (status, _, log) = first.end("-KILL").await;
    assert_eq!(status.code(), None);
    assert!(!log.contains("server.unclean_stop"));
    // A demo cannot consume the warning, even if it is given this folder.
    let demo = Server::start_ready(home.path(), &["--data", data.to_str().unwrap(), "--demo"], &[]);
    assert!(!demo.stop_and_read().contains("server.unclean_stop"));
    assert_eq!(fs::read_to_string(data.join("moot.lock")).unwrap(), mark);
    let log = start().stop_and_read();
    let expected = format!("started=\"{}\"", moot_server::log::Own::moment(started));
    let warnings: Vec<_> = log.lines().filter(|l| l.contains("server.unclean_stop")).collect();
    assert_eq!(warnings.len(), 1, "{log}");
    assert!(warnings[0].ends_with(&expected), "{log}");
    assert!(!start().stop_and_read().contains("server.unclean_stop"));
}

#[tokio::test]
async fn killed_while_starting() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    fs::create_dir(&data).unwrap();
    // Keep the writer busy so the start cannot get past the migrations.
    let db = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    let here = home.path().to_owned();
    db.write(move |_, _| {
        let mut child = moot(&here)
            .args(["serve", "--addr", "127.0.0.1:0", "--data", "data"])
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        until("the first line before the server listens", || {
            fs::read_to_string(here.join("data/moot.lock")).is_ok_and(|s| s.ends_with('\n') && s.lines().count() == 1)
        });
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().code(), None);
        Ok(())
    })
    .await
    .unwrap();
    drop(db);

    // A handled failure reports the kill and clears its own mark.
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap().to_string();
    let out = must_end(moot(home.path()).args(["serve", "--addr", &addr, "--data"]).arg(&data));
    let log = text(out.stderr);
    assert!(log.contains("reason=port"), "{log}");
    assert_eq!(log.matches("server.unclean_stop").count(), 1, "{log}");
    let next = Server::start_ready(home.path(), &["--data", data.to_str().unwrap()], &[]);
    assert!(!next.stop_and_read().contains("server.unclean_stop"));
}

#[tokio::test]
async fn killed_while_stopping() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let args = ["--data", data.to_str().unwrap()];
    let server = Server::start(home.path(), &args, &[]);
    let setup = open_setup_link(&server, server.setup_link.as_deref().unwrap()).await;
    let cookie = setup.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap();
    let key = token(&server, cookie).await;
    // This stream will not answer its close, so the server waits for it while stopping.
    let mut request = format!("ws://{}/harbour-bikes/api/v1/events", server.addr).into_client_request().unwrap();
    request.headers_mut().insert("authorization", format!("Bearer {key}").parse().unwrap());
    let (mut stream, _) = connect_async(request).await.unwrap();
    assert!(matches!(stream.next().await, Some(Ok(Message::Text(_)))));
    assert!(signal(&server.child.id().to_string(), "-TERM"));
    until("the server is stopping", || fs::read_to_string(&server.log).unwrap().contains(" server.stopping "));
    assert_eq!(server.end("-KILL").await.0.code(), None);
    let log = Server::start_ready(home.path(), &args, &[]).stop_and_read();
    assert_eq!(log.matches("server.unclean_stop").count(), 1, "{log}");
}

/// Change only the child's limit. `-S` leaves the hard limit alone, as in a service on a Mac.
fn limited(home: &Path, flag: &str, limit: &str) -> Server {
    let child = Command::new("/bin/sh")
        .env_clear()
        .env("HOME", home)
        .current_dir(home)
        .args(["-c", r#"ulimit "$1" "$2" && shift 2 && exec "$@""#, "sh", flag, limit])
        .args([env!("CARGO_BIN_EXE_moot"), "serve", "--addr", "127.0.0.1:0", "--data"])
        .arg(home.join("data"))
        .stdout(Stdio::piped())
        .stderr(File::create(home.join("log")).unwrap())
        .spawn()
        .unwrap();
    Server::listening(home, child, false)
}

#[tokio::test]
async fn not_accepted() {
    let home = tempfile::tempdir().unwrap();
    let server = limited(home.path(), "-n", "64");
    let open: Vec<_> = (0..70).map(|_| TcpStream::connect(&server.addr).unwrap()).collect();
    until("the listener reports the limit", || fs::read_to_string(&server.log).unwrap().contains("http.not_accepted"));
    drop(open);
    // Until the server has closed those, macOS throws away one waiting connection each time accept finds no free file. Linux keeps them.
    let recovered = async {
        while cfg!(target_os = "macos") && reqwest::get(format!("http://{}/healthz", server.addr)).await.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        server.healthz().await
    };
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), recovered).await.unwrap(), "ok");
    let log = server.stop_and_read();
    assert!(log.lines().any(|l| l.contains("WARN  server.few_files") && l.ends_with("most=64")), "{log}");
    assert!(log.lines().any(|l| l.contains("ERROR http.not_accepted") && l.ends_with("open=64 most=64")), "{log}");
}

/// Fifteen members with twenty streams each. Each can also download the same large, sparse file.
async fn members(data: &Path) -> Vec<(String, String)> {
    let folder = data.join("workspaces/1");
    let store = Store::open(&folder.join("moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let (sha256, size) = ("0".repeat(64), 16_000_000);
    let bytes = folder.join("files/00");
    fs::create_dir_all(&bytes).unwrap();
    File::create(bytes.join(&sha256)).unwrap().set_len(size).unwrap();
    let file =
        store::NewFile { name: "large".into(), kind: "application/octet-stream".into(), size, sha256, shown: None };
    let add = store.write(move |tx, _| {
        let now = Clock::default().now();
        let mut members = Vec::new();
        for n in 0..15 {
            let bot = NewUser { account: None, handle: &format!("bot{n}"), name: "Bot", role: Role::Member };
            let user_id = store::add_user(tx, &bot, now)?;
            let token = format!("moot_{}", auth::secret()?);
            let new = NewToken {
                user_id,
                name: "test",
                hash: &auth::hash(&token),
                may: May::Write,
                manage_until: None,
                created_by: 1,
            };
            store::add_token(tx, &new, now)?;
            let url = store::add_file(tx, user_id, &file, now)?.url;
            members.push((token, url));
        }
        Ok(members)
    });
    add.await.unwrap()
}

#[tokio::test]
async fn open_files() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let setup = Server::start(home.path(), &["--data", data.to_str().unwrap()], &[]);
    assert_eq!(set_up(&setup, setup.setup_link.as_deref().unwrap()).await.0, 200);
    setup.stop_and_read();
    let members = members(&data).await;
    let server = limited(home.path(), "-Sn", "256");
    let healthy =
        async || assert_eq!(tokio::time::timeout(Duration::from_secs(5), server.healthz()).await.unwrap(), "ok");
    let mut streams = Vec::new();
    for (token, _) in &members {
        let url = format!("ws://{}/harbour-bikes/api/v1/events", server.addr);
        for _ in 0..20 {
            let mut request = url.as_str().into_client_request().unwrap();
            request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
            let mut stream =
                tokio::time::timeout(Duration::from_secs(5), connect_async(request)).await.unwrap().unwrap().0;
            assert!(matches!(stream.next().await, Some(Ok(Message::Text(_)))));
            streams.push(stream);
        }
    }
    healthy().await;

    // First one member, then four others. Each can have 20 downloads and 10 uploads at once;
    // the other requests wait or hear 429. None of the downloads reads its body.
    let mut downloads = Vec::new();
    let mut uploads = Vec::new();
    for group in [&members[..1], &members[1..5]] {
        for (i, (token, url)) in group.iter().cycle().take(100).enumerate() {
            let headers = format!("Host: {}\r\nAuthorization: Bearer {token}\r\n", server.addr);
            let mut get = TcpStream::connect(&server.addr).unwrap();
            write!(get, "GET {url} HTTP/1.1\r\n{headers}\r\n").unwrap();
            if i < 20 * group.len() {
                get.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut status = [0; 12];
                get.read_exact(&mut status).unwrap();
                assert_eq!(&status, b"HTTP/1.1 200");
            }
            downloads.push(get);
            let mut put = TcpStream::connect(&server.addr).unwrap();
            write!(put, "POST /harbour-bikes/api/v1/files?name=x HTTP/1.1\r\n{headers}Content-Length: 1000\r\n\r\nx")
                .unwrap();
            uploads.push(put);
        }
        let temp = data.join("workspaces/1/files/tmp");
        let active = if group.len() == 1 { 10 } else { 50 };
        until("each member has ten uploads in progress", || fs::read_dir(&temp).is_ok_and(|all| all.count() == active));
        healthy().await;
    }
    drop((uploads, downloads, streams));
    let log = server.stop_and_read();
    assert!(!log.contains("http.not_accepted") && !log.contains("server.few_files"), "{log}");
}

/// The first check is already on disk when moot says it is listening. No account or running server needed.
#[tokio::test]
async fn the_last_health_report() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let data = home.join("private-folder");
    let path = data.join("server.state");
    let file = home.join(".config/moot/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, format!("data = \"{}\"\nurl = \"https://private-url.example.com\"\n", data.display())).unwrap();
    let first = Server::start_ready(home, &["--max-upload", "123MB"], &[]);
    assert_eq!(first.end("-KILL").await.0.code(), None);
    let saved = fs::metadata(&path).unwrap();
    assert_eq!((saved.mode() & 0o777, saved.len()), (0o600, 16384));
    let before = fs::read(&path).unwrap();
    let demo = Server::start_ready(home, &["--data", data.to_str().unwrap(), "--demo"], &[]);
    demo.stop_and_read();
    assert_eq!(fs::read(&path).unwrap(), before);
    let (_, report) = moot_server::state::read(&data).unwrap();
    for word in ["~/.config/moot/config.toml", "line 1", "line 2", "--max-upload", "MOOT_ADDR"] {
        assert!(report.contains(word), "no {word} in {report}");
    }
    for private in ["private-folder", "private-url", "123MB", "127.0.0.1", home.to_str().unwrap()] {
        assert!(!report.contains(private), "{report}");
    }
    let config = run(home, &["config"]).1;
    assert!(config.lines().nth(1).unwrap().ends_with(": moot server check"));
    let again = Server::start_ready(home, &["--config", file.to_str().unwrap()], &[]);
    let (_, report) = moot_server::state::read(&data).unwrap();
    assert!(report.contains("--config") && report.contains("server.unclean_stop"), "{report}");
    assert!(!report.contains("--max-upload"));
    assert_eq!(fs::metadata(&path).unwrap().ino(), saved.ino());
    again.stop_and_read();
    fs::write(&path, "private-marker\x1b[2J").unwrap();
    let error = moot_server::state::read(&data).unwrap_err().to_string();
    assert!(!error.contains("private-marker") && !error.contains('\x1b'));
}

#[tokio::test]
async fn server_check_on_the_command_line() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let private = home.join("private-oidc-file");
    fs::write(&private, "not-a-real-secret").unwrap();
    let server = Server::start(
        home,
        &["--data", "data", "--database", "sqlite"],
        &[
            ("MOOT_OIDC_CLIENT_SECRET_FILE", private.to_str().unwrap()),
            ("MOOT_UPLOADS", "local"),
            ("MOOT_OIDC_ISSUER", "https://id.example.invalid"),
            ("MOOT_OIDC_NAME", "Harbour ID"),
            ("MOOT_OIDC_CLIENT_ID", "not-a-real-client"),
        ],
    );
    let res = open_setup_link(&server, server.setup_link.as_deref().unwrap()).await;
    let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap();
    let key = server_token(&server, cookie, "manage").await;
    assert_eq!(login(home, &server.url(), &key).0, Some(0));
    let command = |args: &[&str]| {
        let (code, stdout, stderr) = run(home, &[&["server"][..], args].concat());
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{args:?}");
        stdout
    };
    let check: Value = serde_json::from_str(&command(&["check", "--json"])).unwrap();
    assert_eq!(check["settings"]["file"], Value::Null);
    let sources = check["settings"]["settings"].as_array().unwrap();
    assert!(sources.contains(&json!({"name":"data", "source":"--data"})));
    assert!(sources.contains(&json!({"name":"addr", "source":"MOOT_ADDR"})));
    assert!(sources.contains(&json!({"name":"database", "source":"--database"})));
    assert!(sources.contains(&json!({"name":"uploads", "source":"MOOT_UPLOADS"})));
    assert!(sources.contains(&json!({"name":"oidc_client_secret_file", "source":"MOOT_OIDC_CLIENT_SECRET_FILE"})));
    let remote = check.to_string();
    for private in [home.to_str().unwrap(), "private-oidc-file", "not-a-real-secret", "not-a-real-client"] {
        assert!(!remote.contains(private));
    }
    let report = command(&["check"]);
    assert_eq!(report.trim_end(), check["report"].as_str().unwrap().trim_end());
    assert!(!report.contains(home.to_str().unwrap()) && !report.contains(server.addr()));
    let changed = command(&["set-log", "http=debug", "--slow", "200ms", "--for", "30m"]);
    assert!(changed.contains("http=debug") && changed.contains("200ms") && changed.contains("expires at"), "{changed}");
    let reset = command(&["set-log"]);
    assert!(!reset.contains("debug") && !reset.contains("expires at"), "{reset}");
    let problems = command(&["list-problems", "--request", "7k2m9xqd", "--json"]);
    assert_eq!(serde_json::from_str::<Value>(&problems).unwrap()["items"], json!([]));
}
