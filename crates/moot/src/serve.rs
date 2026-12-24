//! `moot serve`: opens the data folder and answers until it is told to stop.

use std::fs::{self, File, TryLockError};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::Uri;
use axum::serve::ListenerExt;
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use moot_server::store::{Error, Store};
use moot_server::{App, Clock, VERSION, demo, http, log};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

pub fn command() -> Command {
    Command::new("serve")
        .about("Runs the server, with the web app inside")
        .arg(
            Arg::new("addr")
                .long("addr")
                .env("MOOT_ADDR")
                .value_name("host:port")
                .default_value("127.0.0.1:8484")
                .help("Where it listens"),
        )
        .arg(
            Arg::new("data")
                .long("data")
                .env("MOOT_DATA")
                .value_name("folder")
                .value_parser(value_parser!(PathBuf))
                .help(format!("Where it keeps everything [default: ~/{DATA}]")),
        )
        .arg(
            Arg::new("url")
                .long("url")
                .env("MOOT_URL")
                .value_name("url")
                .value_parser(public_url)
                .help("The address people open, when HTTPS is in front: https://chat.example.com"),
        )
        .arg(
            Arg::new("demo")
                .long("demo")
                .action(ArgAction::SetTrue)
                .help("Shows a made-up team. Everything is in memory, and gone when it stops"),
        )
}

pub fn run(args: &ArgMatches) -> Result<(), String> {
    let data = match args.get_one::<PathBuf>("data") {
        // Also with a data folder in the environment, as in the Docker image: the demo never touches it.
        _ if args.get_flag("demo") => None,
        Some(data) => Some(data.clone()),
        None => Some(std::env::home_dir().ok_or("There is no home folder. Pass --data.")?.join(DATA)),
    };
    let addr = args.get_one::<String>("addr").map_or("", String::as_str);
    let url = args.get_one::<String>("url").cloned();

    // Until this function ends, so also while the last write finishes.
    let _lock = data.as_deref().map(lock).transpose()?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let done = runtime.block_on(serve(data.as_deref(), addr, url));
    // A write that is still running may finish.
    runtime.shutdown_timeout(Duration::from_secs(1));
    done
}

/// Without a data folder: the demo.
async fn serve(data: Option<&Path>, addr: &str, url: Option<String>) -> Result<(), String> {
    let (clock, limits) = clock_and_limits()?;
    let store = match data {
        Some(data) => open(&data.join("moot.db"), clock.clone())?,
        None => Store::in_memory(clock.clone()).map_err(|e| e.to_string())?,
    };
    let app = App { url, limits, ..App::new(store, clock) };
    if data.is_none() {
        demo::fill(&app).await.map_err(|e| e.to_string())?;
    }

    // Before the first line on stdout: whoever reads that may send the signal at once.
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let stop = async move {
        tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
        log("Stopping");
    };

    let listener = TcpListener::bind(addr).await.map_err(|e| format!("Cannot listen on {addr}: {e}"))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    match data {
        Some(data) => log(format_args!("moot {VERSION}, data in {}", data.display())),
        None => log(format_args!("moot {VERSION}, a demo in memory")),
    }
    let mut out = std::io::stdout();
    // stdout may be a file, or closed; neither stops the server.
    let _ = writeln!(out, "Listening on http://{local}").and_then(|()| out.flush());

    // A small frame goes out at once and does not wait for the answer to the one before.
    let listener = listener.tap_io(|tcp| drop(tcp.set_nodelay(true)));
    let router = http::router(app.clone()).fallback(moot_web::asset);
    http::serve(listener, app, router, stop).await.map_err(|e| e.to_string())
}

fn open(file: &Path, clock: Clock) -> Result<Arc<Store>, String> {
    Store::open(file, clock).map_err(|e| match e {
        Error::Sql(e) => format!("Cannot open {}: {e}", file.display()),
        e => e.to_string(),
    })
}

/// The data folder of the OS, from the home folder.
const DATA: &str = if cfg!(target_os = "macos") { "Library/Application Support/moot" } else { ".local/share/moot" };

/// Makes the folder, and holds it for as long as the file lives: one server per folder.
fn lock(data: &Path) -> Result<File, String> {
    let failed = |e| format!("Cannot use {}: {e}", data.display());
    fs::DirBuilder::new().recursive(true).mode(0o700).create(data).map_err(failed)?;
    let file = File::options().create(true).append(true).mode(0o600).open(data.join("moot.lock")).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(format!("Another moot is already using {}.", data.display())),
        Err(TryLockError::Error(e)) => Err(failed(e)),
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
