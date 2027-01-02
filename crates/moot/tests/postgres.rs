//! Exercise the Postgres instance lock through the built `moot` on a disposable cluster.
#![allow(clippy::unwrap_used)] // Test helpers, as in cli.rs.

use std::env;
use std::fs::{self, File};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

#[test]
#[ignore = "scripts/test-postgres.sh cargo test -p moot --test postgres -- --ignored"]
fn setup_link_competing_serve_and_loss_of_the_postgres_lock() {
    let host = env::var("PGHOST").expect("run with scripts/test-postgres.sh");
    let suffix = host.strip_prefix("/tmp/moot-pg.").expect("not the helper's socket folder");
    assert!(suffix.len() == 10 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()));
    assert_eq!(env::var("PGUSER").as_deref(), Ok("postgres"));

    let home = tempfile::tempdir_in(&host).unwrap();
    let url = format!("postgresql:///postgres?user=postgres&host={host}&sslmode=disable");
    let moot = |command: &str, data: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_moot"));
        cmd.env_clear()
            .current_dir(home.path())
            .env("HOME", home.path())
            .env("MOOT_DATABASE", "postgres")
            .env("MOOT_POSTGRES_URL", &url)
            .env("MOOT_ADDR", "127.0.0.1:0")
            .args([command, "--data"])
            .arg(home.path().join(data));
        cmd
    };
    // A shell may still have the first-start variables. Neither link can create the missing schemas.
    for (name, args) in [("setup-link", &[][..]), ("sign-in-link", &["sanne"][..])] {
        let mut link =
            Process::start(moot(name, "empty").args(args).env("MOOT_POSTGRES_INIT", "1").env("MOOT_UPLOAD_INIT", "1"));
        assert_eq!(link.exit().code(), Some(1), "{}", link.stderr());
        assert!(link.stdout().is_empty());
        assert!(link.stderr().contains("The Postgres server schema is missing."), "{}", link.stderr());
    }
    let mut uninitialized = Process::start(&mut moot("serve", "original"));
    assert_eq!(uninitialized.exit().code(), Some(1), "{}", uninitialized.stderr());
    assert!(uninitialized.stderr().contains("The Postgres server schema is missing."));

    let mut server = Process::start(moot("serve", "original").env("MOOT_POSTGRES_INIT", "1"));
    let port = server.listening();

    fs::create_dir(home.path().join("empty")).unwrap();
    let mut link = Process::start(moot("setup-link", "empty").env("MOOT_ADDR", format!("127.0.0.1:{port}")));
    assert!(link.exit().success(), "{}", link.stderr());
    let prefix = format!("http://localhost:{port}/setup#");
    assert!(link.stdout().trim_end().strip_prefix(&prefix).is_some_and(moot_server::auth::is_secret));

    let mut other = Process::start(&mut moot("serve", "other"));
    assert_eq!(other.exit().code(), Some(1), "{}", other.stderr());
    assert!(other.stdout().is_empty());
    let error = other.stderr();
    assert!(error.contains("Another moot server is using this Postgres database."), "{error}");
    assert!(server.child.try_wait().unwrap().is_none());

    // Only the helper's psql and socket. A scalar subquery refuses to kill multiple sessions.
    let path = env::var_os("PATH").unwrap();
    let psql = env::split_paths(&path).map(|dir| dir.join("psql")).find(|p| p.is_file()).unwrap();
    let sql = "SELECT pg_terminate_backend((
        SELECT pid FROM pg_locks WHERE locktype = 'advisory' AND granted
        AND database = (SELECT oid FROM pg_database WHERE datname = 'postgres')
    ), 5000)";
    let mut kill = Process::start(
        Command::new(psql)
            .env_clear()
            .current_dir(home.path())
            .env("HOME", home.path())
            .env("PGPASSFILE", home.path().join(".pgpass"))
            .args(["-X", "-v", "ON_ERROR_STOP=1", "-w", "-At"])
            .args(["-h", &host, "-p", "5432", "-U", "postgres", "-d", "postgres", "-c", sql]),
    );
    assert!(kill.exit().success(), "{}", kill.stderr());
    assert_eq!(kill.stdout().trim(), "t", "{}", kill.stderr());
    assert_eq!(server.exit().code(), Some(1), "{}", server.stderr());

    // Even before setup, the database must not claim a second local upload folder.
    for args in [&[][..], &["--postgres-init"]] {
        let mut wrong = Process::start(moot("serve", "empty").args(args));
        assert!(!wrong.exit().success());
        assert!(wrong.stderr().contains("original data folder"), "{}", wrong.stderr());
    }

    let mut restarted = Process::start(&mut moot("serve", "original"));
    restarted.listening();
}

/// Separate files let us poll readiness and exit without ever blocking on a pipe.
struct Process {
    child: Child,
    output: TempDir,
}

impl Process {
    fn start(command: &mut Command) -> Self {
        let output = tempfile::tempdir().unwrap();
        let child = command
            .stdin(Stdio::null())
            .stdout(File::create(output.path().join("stdout")).unwrap())
            .stderr(File::create(output.path().join("stderr")).unwrap())
            .spawn()
            .unwrap();
        Self { child, output }
    }

    fn stdout(&self) -> String {
        fs::read_to_string(self.output.path().join("stdout")).unwrap()
    }

    fn stderr(&self) -> String {
        fs::read_to_string(self.output.path().join("stderr")).unwrap()
    }

    fn listening(&mut self) -> u16 {
        let start = Instant::now();
        loop {
            assert!(self.child.try_wait().unwrap().is_none(), "{}", self.stderr());
            if let Some((line, _)) = self.stdout().split_once('\n') {
                let port = line.strip_prefix("Listening on http://localhost:").unwrap().parse().unwrap();
                assert_ne!(port, 0);
                return port;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "not listening: {}", self.stderr());
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn exit(&mut self) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "still running: {}", self.stderr());
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
