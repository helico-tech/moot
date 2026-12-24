//! `moot serve`: opens the data folder and answers until it is told to stop.

use std::fs::{self, File, TryLockError};
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::http::Uri;
use axum::serve::ListenerExt;
use clap::{Arg, ArgMatches, Command, value_parser};
use moot_server::store::{Error, Store};
use moot_server::{App, Clock, http, log};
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
}

pub fn run(args: &ArgMatches) -> Result<(), String> {
    let data = match args.get_one::<PathBuf>("data") {
        Some(data) => data.clone(),
        None => std::env::home_dir().ok_or("There is no home folder. Pass --data.")?.join(DATA),
    };
    let addr = args.get_one::<String>("addr").map_or("", String::as_str);
    let url = args.get_one::<String>("url").cloned();

    // Until this function ends, so also while the last write finishes.
    let _lock = lock(&data)?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let done = runtime.block_on(serve(&data, addr, url));
    // A write that is still running may finish.
    runtime.shutdown_timeout(Duration::from_secs(1));
    done
}

async fn serve(data: &Path, addr: &str, url: Option<String>) -> Result<(), String> {
    let (clock, limits) = clock_and_limits()?;
    let file = data.join("moot.db");
    let store = Store::open(&file, clock.clone()).map_err(|e| match e {
        Error::Sql(e) => format!("Cannot open {}: {e}", file.display()),
        e => e.to_string(),
    })?;
    let app = App { url, limits, ..App::new(store, clock) };

    // Before the first line on stdout: whoever reads that may send the signal at once.
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let stop = async move {
        tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
        log("Stopping");
    };

    let listener = TcpListener::bind(addr).await.map_err(|e| format!("Cannot listen on {addr}: {e}"))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    log(format_args!("moot {}, data in {}", env!("CARGO_PKG_VERSION"), data.display()));
    let mut out = std::io::stdout();
    // stdout may be a file, or closed; neither stops the server.
    let _ = writeln!(out, "Listening on http://{local}").and_then(|()| out.flush());

    // A small frame goes out at once and does not wait for the answer to the one before.
    let listener = listener.tap_io(|tcp| drop(tcp.set_nodelay(true)));
    http::serve(listener, app.clone(), http::router(app), stop).await.map_err(|e| e.to_string())
}

/// The data folder of the OS, from the home folder.
const DATA: &str = if cfg!(target_os = "macos") { "Library/Application Support/moot" } else { ".local/share/moot" };

/// Makes the folder, and holds it for as long as the file lives: one server per folder.
fn lock(data: &Path) -> Result<File, String> {
    let failed = |e| format!("Cannot use {}: {e}", data.display());
    fs::DirBuilder::new().recursive(true).mode(0o700).create(data).map_err(failed)?;
    let file = File::options().create(true).append(true).open(data.join("moot.lock")).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(format!("Another moot is already using {}.", data.display())),
        Err(TryLockError::Error(e)) => Err(failed(e)),
    }
}

/// `https://chat.example.com`, without a path: moot is a site of its own.
fn public_url(s: &str) -> Result<String, String> {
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
