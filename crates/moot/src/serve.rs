//! `moot serve`: opens the data folder and answers until it is told to stop.

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::http::Uri;
use axum::serve::ListenerExt;
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use moot_server::{Clock, Server, Settings, VERSION, demo, http, log};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::links;

pub fn command() -> Command {
    Command::new("serve").about("Runs the server, with the web app inside").args(where_it_is()).arg(
        Arg::new("demo")
            .long("demo")
            .action(ArgAction::SetTrue)
            .help("Shows a made-up team. Everything is in memory, and gone when it stops"),
    )
}

/// The settings of a server that a command on the same machine needs too.
pub fn where_it_is() -> [Arg; 3] {
    [
        Arg::new("addr")
            .long("addr")
            .env("MOOT_ADDR")
            .value_name("host:port")
            .default_value("127.0.0.1:8484")
            .help("Where it listens"),
        Arg::new("data")
            .long("data")
            .env("MOOT_DATA")
            .value_name("folder")
            .value_parser(value_parser!(PathBuf))
            .help(format!("Where it keeps everything [default: ~/{DATA}]")),
        Arg::new("url")
            .long("url")
            .env("MOOT_URL")
            .value_name("url")
            .value_parser(public_url)
            .help("The address people open, when HTTPS is in front: https://chat.example.com"),
    ]
}

/// The data folder that was named, or that of the OS.
pub fn folder(args: &ArgMatches) -> Result<PathBuf, String> {
    match args.get_one::<PathBuf>("data") {
        Some(data) => Ok(data.clone()),
        None => Ok(std::env::home_dir().ok_or("There is no home folder. Pass --data.")?.join(DATA)),
    }
}

/// Where a person on this machine opens it, without a slash at the end. It says `localhost` where it can: browsers have no
/// passkeys at an address of numbers.
pub fn home(url: Option<&str>, addr: &str) -> String {
    match (url, addr.parse::<SocketAddr>()) {
        (Some(url), _) => url.into(),
        // To listen everywhere is no address to go to.
        (None, Ok(addr)) if addr.ip().is_unspecified() || addr.ip().is_loopback() => {
            format!("http://localhost:{}", addr.port())
        }
        (None, _) => format!("http://{addr}"),
    }
}

pub fn run(args: &ArgMatches) -> Result<(), String> {
    // Also with a data folder in the environment, as in the Docker image: the demo never touches it.
    let data = if args.get_flag("demo") { None } else { Some(folder(args)?) };
    let addr = args.get_one::<String>("addr").map_or("", String::as_str);
    let url = args.get_one::<String>("url").cloned();

    let max_upload = max_upload()?;

    // Until this function ends, so also while the last write finishes.
    let _lock = data.as_deref().map(lock).transpose()?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let done = runtime.block_on(serve(data.as_deref(), addr, url, max_upload));
    // A write that is still running may finish.
    runtime.shutdown_timeout(Duration::from_secs(1));
    done
}

/// The most bytes in one file.
fn max_upload() -> Result<u64, String> {
    let Some(most) = std::env::var_os("MOOT_MAX_UPLOAD") else { return Ok(Settings::default().max_upload) };
    let most = most.to_str().and_then(|most| most.parse().ok()).filter(|most| *most > 0);
    Ok(most.ok_or("Write MOOT_MAX_UPLOAD as a number of bytes, like 50000000.")?)
}

/// Without a data folder: the demo.
async fn serve(data: Option<&Path>, addr: &str, url: Option<String>, max_upload: u64) -> Result<(), String> {
    let (clock, limits) = clock_and_limits()?;
    let settings = Settings { clock, url, limits, max_upload, ..Default::default() };
    let server = match data {
        Some(data) => Server::open(data, settings).await,
        None => demo::server(settings).await,
    };
    let server = server.map_err(|e| e.to_string())?;

    // Before the first line on stdout: whoever reads that may send the signal at once.
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let stop = async move {
        tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
        log("Stopping");
        // Such as when the disk is slow: closing the databases can take longer than anybody waits. Docker kills after 10 seconds.
        // What was written is safe without that. It is in the `-wal` files, and the next start puts it into the databases.
        let late = || {
            std::thread::sleep(STOP);
            log("Stopping took too long, so the databases were not closed. Nothing that was saved is lost.");
            std::process::exit(0);
        };
        // Without a thread to spare it takes as long as it takes.
        let _ = std::thread::Builder::new().spawn(late);
    };

    let listener = TcpListener::bind(addr).await.map_err(|e| format!("Cannot listen on {addr}: {e}"))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    let setup = links::new_setup_token(&server.accounts, server.clock.now()).await.map_err(|e| e.to_string())?;
    match data {
        Some(data) => log(format_args!("moot {VERSION}, data in {}", data.display())),
        None => log(format_args!("moot {VERSION}, a demo in memory")),
    }
    for line in server.warnings(local).await.map_err(|e| e.to_string())? {
        log(line);
    }
    let mut out = std::io::stdout();
    // stdout may be a file, or closed; neither stops the server.
    let mut say = |line: String| drop(writeln!(out, "{line}").and_then(|()| out.flush()));
    say(format!("Listening on {}", home(None, &local.to_string())));
    if let Some(token) = setup {
        say(format!("Set up moot: {}", links::setup_url(&home(server.url.as_deref(), &local.to_string()), &token)));
    }
    if data.is_none() {
        say(format!("Open {} and pick somebody.", home(None, &local.to_string())));
    }

    // A small frame goes out at once and does not wait for the answer to the one before.
    let listener = listener.tap_io(|tcp| drop(tcp.set_nodelay(true)));
    let router = http::router(server.clone()).fallback(moot_web::asset);
    http::serve(listener, server, router, stop).await;
    Ok(())
}

/// The most that a stop takes: what `Times::stop` gives to requests and streams, a second for the last write, and then the databases.
const STOP: Duration = Duration::from_millis(9500);

/// The data folder of the OS, from the home folder.
const DATA: &str = if cfg!(target_os = "macos") { "Library/Application Support/moot" } else { ".local/share/moot" };

/// Makes the folder, and holds it for as long as the file lives: one server per folder.
fn lock(data: &Path) -> Result<File, String> {
    let failed = |e| cannot_use(data, &e);
    fs::DirBuilder::new().recursive(true).mode(0o700).create(data).map_err(failed)?;
    let file = File::options().create(true).append(true).mode(0o600).open(data.join("moot.lock")).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => can_write(data).map(|()| file).map_err(failed),
        Err(TryLockError::WouldBlock) => Err(format!("Another moot is already using {}.", data.display())),
        Err(TryLockError::Error(e)) => Err(failed(e)),
    }
}

/// The lock may be from a day when this user could still make files here. Whoever calls it holds that.
fn can_write(data: &Path) -> io::Result<()> {
    let file = data.join("moot.lock.try");
    File::options().create(true).append(true).mode(0o600).open(&file)?;
    fs::remove_file(file)
}

/// One line for whoever starts moot. hosting.md, section 3.
fn cannot_use(data: &Path, e: &io::Error) -> String {
    let folder = data.display();
    match e.kind() {
        ErrorKind::PermissionDenied => format!(
            "moot cannot write in {folder}. It runs as {}. {} to that user, or name another folder with --data.",
            user(),
            if data.exists() { "Give the folder and what is in it" } else { "Make the folder and give it" },
        ),
        ErrorKind::ReadOnlyFilesystem => format!(
            "moot cannot write in {folder}. It runs as {}, and nobody can write there: the disk is read-only. Name \
             another folder with --data.",
            user()
        ),
        _ => format!("Cannot use {folder}: {e}"),
    }
}

/// Who runs this process, as `id` says it: std does not know. The name is missing in a container that got only a number.
fn user() -> String {
    let id = |what| {
        let out = std::process::Command::new("id").arg(what).output().ok().filter(|out| out.status.success())?;
        Some(String::from_utf8(out.stdout).ok()?.trim().to_string())
    };
    match (id("-un"), id("-u")) {
        (Some(name), Some(number)) => format!("the user {name} ({number})"),
        (None, Some(number)) => format!("the user {number}"),
        _ => "another user".into(),
    }
}

/// `https://chat.example.com`, without a path: moot is a site of its own.
pub fn public_url(s: &str) -> Result<String, String> {
    let wrong = || "write it like https://chat.example.com".to_string();
    let uri: Uri = s.parse().map_err(|_| wrong())?;
    match (uri.scheme_str(), uri.authority(), uri.path(), uri.query()) {
        (Some(scheme @ ("http" | "https")), Some(host), "/", None) if !host.as_str().contains('@') => {
            Ok(format!("{scheme}://{host}"))
        }
        _ => Err(wrong()),
    }
}

/// The server that a command asks, and the workspace there: `https://chat.example.com/harbour-bikes`. Without a workspace it is
/// the server alone.
pub fn workspace_url(s: &str) -> Result<(String, Option<String>), String> {
    let wrong = |_| "write it like https://chat.example.com/harbour-bikes".to_string();
    let whole = s.strip_suffix('/').unwrap_or(s);
    let host = whole.find("://").map_or(0, |i| i + 3);
    let (url, workspace) = match whole[host..].split_once('/') {
        Some((name, workspace)) => (&whole[..host + name.len()], Some(workspace)),
        None => (whole, None),
    };
    let is_one = |name: &str| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if workspace.is_some_and(|name| !is_one(name)) {
        return Err(wrong(String::new()));
    }
    Ok((public_url(url).map_err(wrong)?, workspace.map(str::to_string)))
}

/// Only a debug build lets a test choose the time and switch the rate limits off.
#[cfg(debug_assertions)]
fn clock_and_limits() -> Result<(Clock, bool), String> {
    let clock = match std::env::var("MOOT_TEST_NOW") {
        Ok(now) => Clock::stopped_at(moot_api::Time(now.parse().map_err(|e| format!("MOOT_TEST_NOW: {e}"))?)),
        Err(_) => Clock::default(),
    };
    Ok((clock, std::env::var("MOOT_TEST_LIMITS").as_deref() != Ok("off")))
}

#[cfg(not(debug_assertions))]
fn clock_and_limits() -> Result<(Clock, bool), String> {
    Ok((Clock::default(), true))
}
