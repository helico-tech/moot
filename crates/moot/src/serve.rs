//! `moot serve`: opens the data folder and answers until it is told to stop.

mod listener;

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, IsTerminal, Write};
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::{ErrorCode, Time};
use moot_server::log::{self, Own, event};
use moot_server::settings::{Config, Format, public_url};
use moot_server::{Clock, Server, Settings, VERSION, auth, demo, http, metrics, store};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::cli::Failure;
use crate::config::{self, For, Found, Notes, user};
use crate::help;
use crate::links;
use crate::project::{LOCK, Project, Where, first_line, is_taken};

/// The start of the first line on stdout. `moot start` waits for it.
pub const LISTENING: &str = "Listening on ";

pub fn command() -> Command {
    let demo = Arg::new("demo")
        .long("demo")
        .action(ArgAction::SetTrue)
        .conflicts_with("config")
        .help("Show a made-up team. It is only in memory, and gone when it stops");
    let details =
        "It runs until you press Ctrl+C. moot config shows what counts of the options, the variables and the file.";
    let command = Command::new("serve")
        .about("Run the server, with the web app inside")
        .args(config::options(|_| true))
        .arg(demo);
    help::page(
        command,
        details,
        &["moot serve", "moot serve --url https://chat.example.com", "moot serve --demo"],
        false,
    )
}

fn failed(why: impl Into<String>) -> Failure {
    Failure::here(ErrorCode::Internal, why)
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

/// Why it did not start.
struct NotStarted {
    /// For the log, which has no more of it than a word and the folder.
    reason: &'static str,
    /// For whoever started it.
    failure: Failure,
}

impl From<store::Error> for NotStarted {
    fn from(e: store::Error) -> Self {
        because("data")(e.to_string())
    }
}

/// `?` with a word for the log.
fn because<T: ToString>(reason: &'static str) -> impl Fn(T) -> NotStarted {
    move |why| NotStarted { reason, failure: failed(why.to_string()) }
}

pub fn run(args: &ArgMatches) -> Result<(), Failure> {
    let (began, mut notes) = (Instant::now(), Notes::new());
    let found = config::find(args, For::Serve, &mut notes);
    // When it is a setting that is wrong, the form of the lines may be too.
    let form = found.as_ref().map_or_else(
        |_| log::Settings::default(),
        |found| {
            let Config { log, log_format, log_slow, .. } = &found.config;
            log::Settings { levels: *log, json: *log_format == Format::Json, slow: log_slow.0 }
        },
    );
    // Even when the environment names real data and a real log, the demo touches neither.
    let real = found.as_ref().ok().filter(|_| !args.get_flag("demo"));
    // A second start must not trim or turn the running server's log, even with a smaller --log-size.
    let lock = real.map(|found| Lock::take(&found.place.data).map(Arc::new));
    let file = real.filter(|_| matches!(lock, Some(Ok(_)))).and_then(|found| {
        let path = found.config.log_file.clone()?;
        Some(log::LogFile { path, size: found.config.log_size.0 })
    });
    // Without a log it does not run: nobody would know why anything is wrong.
    log::start(form, file).map_err(|e| failed(format!("Cannot start the log: {e}")))?;
    let data = real.map(|found| Own::folder(&found.place.data));
    let held = lock.as_ref().and_then(|result| result.as_ref().ok()).cloned();
    if let Some(started) = held.as_ref().and_then(|lock| lock.unclean) {
        event::server::unclean_stop { started: Own::moment(started) }.log();
    }
    let done = match found {
        Ok(found) => with(found, notes, lock, began),
        Err(failure) => {
            tell_of(notes);
            Err(NotStarted { reason: "settings", failure })
        }
    };
    let done = done.map_err(|NotStarted { reason, failure }| {
        let folder = data.filter(|_| ["folder", "in_use", "data"].contains(&reason));
        event::server::not_started { reason, folder }.log();
        failure
    });
    match STOPPING.get() {
        Some(since) => {
            // From here on nobody has to say that it takes too long.
            CLOSED.store(true, Relaxed);
            event::server::stopped { ms: log::ms(*since), up_seconds: began.elapsed().as_secs() as i64 }.log();
            log::flush(STOP.saturating_sub(since.elapsed()).min(LAST_LINES));
        }
        None => log::flush(LAST_LINES),
    }
    // A handled start failure ends the run too. A kill or a panic, even while starting or stopping, skips this.
    if let Some(lock) = held {
        lock.file.set_len(0).map_err(|e| failed(format!("Cannot clear {LOCK}: {e}")))?;
    }
    done
}

/// What may be wrong with the settings.
fn tell_of(notes: Notes) {
    notes.into_iter().for_each(|what| event::server::setting { what }.log());
}

fn with(
    found: Found,
    notes: Notes,
    lock: Option<Result<Arc<Lock>, NotStarted>>,
    began: Instant,
) -> Result<(), NotStarted> {
    let sources = if lock.is_some() { found.sources() } else { Vec::new() };
    let Found { config, place, file, config_file, .. } = found;
    let (addr, url, max_upload) = (place.addr.clone(), place.url.clone(), config.max_upload.0);
    let place = lock.as_ref().map(|_| place);
    // Whoever looks for a setting that does nothing sees whether moot read their file. The number is for whose server hangs.
    let parts = [file.as_deref().map(Path::new), place.as_ref().map(|place| place.data.as_path())];
    let sentence = match parts {
        [Some(_), Some(_)] => "settings in {}, data in {}",
        [None, Some(_)] => "data in {}",
        _ => "a demo in memory",
    };
    let shown = Own::says(sentence, &parts.into_iter().flatten().map(Own::folder).collect::<Vec<_>>());
    event::server::starting { version: VERSION, process: std::process::id().into(), place: shown }.log();
    tell_of(notes);
    let provider = config.provider().map_err(because("settings"))?;

    let lock = lock.transpose()?;
    if let Some(lock) = &lock {
        lock.begin().map_err(|e| because("folder")(format!("Cannot write in {LOCK}: {e}")))?;
    }
    listener::raise_limit();
    if let Some(place) = &place {
        log::disk::check(&place.data);
    }
    let runtime = tokio::runtime::Runtime::new().map_err(because("other"))?;
    let held = place.as_ref().zip(lock.as_ref());
    let (clock, limits) = clock_and_limits().map_err(because("settings"))?;
    let asset = |path: &str| moot_web::ASSETS.iter().find(|file| file.path == path).map(|file| file.path);
    let settings = Settings {
        clock,
        url,
        limits,
        max_upload,
        asset,
        // Nobody of the demo has an account anywhere else, or a log on disk.
        provider: provider.filter(|_| held.is_some()),
        log_path: config.log_file.clone().filter(|_| held.is_some()),
        config_file,
        sources,
        last_stop_unclean: lock.as_ref().is_some_and(|lock| lock.unclean.is_some()),
        ..Default::default()
    };
    let done = runtime.block_on(serve(held, &addr, settings, &config, began));
    // A write that is still running may finish.
    runtime.shutdown_timeout(Duration::from_secs(1));
    done
}

/// Without a data folder: the demo.
async fn serve(
    held: Option<(&Where, &Arc<Lock>)>,
    addr: &str,
    settings: Settings,
    config: &Config,
    began: Instant,
) -> Result<(), NotStarted> {
    let data = held.map(|(place, _)| place.data.as_path());
    let project = held.and_then(|(place, _)| place.project.clone());
    let metrics = config.metrics.as_ref().map(|addr| (metrics::start(began), &addr.0));
    let server = match data {
        Some(data) => Server::open(data, settings).await?,
        None => demo::server(settings).await?,
    };

    // Before the first line on stdout: whoever reads that may send the signal at once.
    let mut term = signal(SignalKind::terminate()).map_err(because("other"))?;
    let mut int = signal(SignalKind::interrupt()).map_err(because("other"))?;
    let lock = held.map(|(_, lock)| lock.clone());
    let told = project.clone().zip(lock.clone());
    let stop = async move {
        let reason =
            tokio::select! { _ = term.recv() => "signal", _ = int.recv() => "signal", why = told_to_stop(told) => why };
        let since = *STOPPING.get_or_init(Instant::now);
        event::server::stopping { reason }.log();
        if let Some(lock) = lock {
            lock.stops();
        }
        // Such as when the disk is slow: closing the databases can take longer than anybody waits. Docker kills after 10 seconds.
        // What was written is safe without that. It is in the `-wal` files, and the next start puts it into the databases.
        let late = move || {
            std::thread::sleep(STOP.saturating_sub(since.elapsed() + LATE_LINES));
            if CLOSED.load(Relaxed) {
                return;
            }
            event::server::cut_off { what: "databases", connections: None, streams: None }.log();
            log::flush(STOP.saturating_sub(since.elapsed()));
            std::process::exit(0);
        };
        // Without a thread to spare it takes as long as it takes.
        let _ = std::thread::Builder::new().spawn(late);
    };

    if let Some(project) = &project {
        for at in std::iter::once(addr).chain(metrics.map(|(_, at)| at.as_str())) {
            let port = at.parse::<SocketAddr>().map_or(0, |addr| addr.port());
            if port != 0 && is_taken(port) {
                return Err(because("port")(format!(
                    "Another program has port {port}. End that one, or change the port in {}.",
                    project.file().display()
                )));
            }
        }
    }
    let listener =
        TcpListener::bind(addr).await.map_err(|e| because("port")(format!("Cannot listen on {addr}: {e}")))?;
    let local = listener.local_addr().map_err(because("other"))?;
    let metrics = if let Some((counts, addr)) = metrics {
        let port = TcpListener::bind(addr)
            .await
            .map_err(|e| because("port")(format!("Cannot listen for metrics on {addr}: {e}")))?;
        if port.local_addr().map_err(because("port"))?.port() == local.port() {
            return Err(because("port")("Use a different port for metrics than for the chat."));
        }
        Some(counts.serve(listener::Incoming(port), server.clone()))
    } else {
        None
    };
    // The link makes whoever has it the first server admin, and what is no terminal is most often a log.
    let is_terminal = io::stdout().is_terminal();
    let setup =
        if is_terminal { links::new_setup_token(&server.accounts, server.clock.now(), false).await? } else { None };
    if !is_terminal && !server.accounts.read(store::has_accounts).await? {
        event::server::waits_for_setup {}.log();
    }
    tell_of(server.warnings(local).await?);
    server.check_health().await;
    if let Some((_, lock)) = held {
        lock.listens(local).map_err(|e| because("folder")(format!("Cannot write in {LOCK}: {e}")))?;
    }
    let (address, workspaces) = (Own::address(local), server.workspaces().len() as i64);
    event::server::ready { version: VERSION, address, workspaces, ms: log::ms(began) }.log();
    let mut out = io::stdout();
    // stdout may be a file, or closed; neither stops the server.
    let mut say = |line: String| drop(writeln!(out, "{line}").and_then(|()| out.flush()));
    // `moot start` waits for it, whatever the form of the log is: that goes to a file.
    if config.log_format != Format::Json || project.is_some() || is_terminal {
        say(format!("{LISTENING}{}", home(None, &local.to_string())));
        if let Some(token) = setup {
            say(format!("Set up moot: {}", links::setup_url(&home(server.url.as_deref(), &local.to_string()), &token)));
        }
        if data.is_none() {
            say(format!("Open {} and pick somebody.", home(None, &local.to_string())));
        }
    }

    let listener = listener::Incoming(listener);
    let router = moot_web::with_file_pages(http::router(server.clone())).fallback(moot_web::asset);
    let chat = http::serve(listener, server, router, stop);
    if let Some(metrics) = metrics {
        tokio::join!(chat, metrics);
    } else {
        chat.await;
    }
    Ok(())
}

/// The most that a stop takes: what `Times::stop` gives to requests and streams, a second for the last write, and then the databases.
const STOP: Duration = Duration::from_millis(9500);
/// How much of that is for the last lines, when the databases did not close.
const LATE_LINES: Duration = Duration::from_millis(300);
/// How long moot waits for the last lines at any end.
const LAST_LINES: Duration = Duration::from_secs(1);

/// When the stop began, and whether all is closed. A process stops once.
static STOPPING: OnceLock<Instant> = OnceLock::new();
static CLOSED: AtomicBool = AtomicBool::new(false);

/// Ends when `moot stop` means this server, and when its folder was removed or moved: there may be a new one by then.
async fn told_to_stop(who: Option<(Project, Arc<Lock>)>) -> &'static str {
    let Some((project, lock)) = who else { return std::future::pending().await };
    let (stop, ours) = (project.stop(), project.data().join(LOCK));
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if first_line(&stop).is_ok_and(|run| run.as_ref() == Some(&lock.run)) {
            return "told";
        }
        let gone = match first_line(&ours) {
            Ok(run) => run.as_ref() != Some(&lock.run),
            Err(e) => matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
        };
        if gone {
            return "folder_gone";
        }
    }
}

/// One server per folder: held for as long as this lives. In the file is who holds it, for the commands of a project folder:
/// contract.md, section 2, "One server per folder".
struct Lock {
    file: File,
    /// The first line: new at each start.
    run: String,
    /// When the previous run started, if it never cleared its mark.
    unclean: Option<Time>,
}

impl Lock {
    /// Makes the folder too.
    fn take(data: &Path) -> Result<Self, NotStarted> {
        let failed = |e: io::Error| because("folder")(cannot_use(data, &e));
        fs::DirBuilder::new().recursive(true).mode(0o700).create(data).map_err(failed)?;
        let file =
            File::options().create(true).read(true).append(true).mode(0o600).open(data.join(LOCK)).map_err(failed)?;
        let since = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                // Perhaps by a command that only looks, for a moment.
                Err(TryLockError::WouldBlock) if since.elapsed() < Duration::from_secs(1) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(because("in_use")(format!("Another moot is already using {}.", data.display())));
                }
                Err(TryLockError::Error(e)) => return Err(failed(e)),
            }
        }
        can_write(data).map_err(failed)?;
        // A command must not go to an old address. Keep the first line until the log has heard of it.
        let mut bytes = [0; 128];
        let len = file.read_at(&mut bytes, 0).map_err(failed)?;
        let first = bytes[..len].iter().position(|&b| b == b'\n').map_or(0, |end| end + 1);
        file.set_len(first as u64).map_err(failed)?;
        let unclean = Self::started(&bytes[..first]);
        let id = auth::secret().map_err(|e| because("other")(e.message))?;
        let run = format!("{id} {}", Clock::default().now().0);
        Ok(Self { file, run, unclean })
    }

    /// A first line from an older version has no time and says nothing about how it stopped.
    fn started(first: &[u8]) -> Option<Time> {
        let (id, when) = std::str::from_utf8(first).ok()?.strip_suffix('\n')?.split_once(' ')?;
        if !auth::is_secret(id) {
            return None;
        }
        when.parse().ok().map(Time)
    }

    /// The first line marks an unfinished run, independently of whether it is listening.
    fn begin(&self) -> io::Result<()> {
        self.file.set_len(0)?;
        (&self.file).write_all(format!("{}\n", self.run).as_bytes())?;
        self.file.sync_data()
    }

    /// Adds the second line: where it listens.
    fn listens(&self, addr: SocketAddr) -> std::io::Result<()> {
        (&self.file).write_all(format!("{addr}\n").as_bytes())
    }

    /// Takes it out again. A command then sends nothing any more.
    fn stops(&self) {
        let _ = self.file.set_len(self.run.len() as u64 + 1);
    }
}

/// The lock may be from a day when this user could still make files here. Whoever calls it holds that.
fn can_write(data: &Path) -> io::Result<()> {
    let file = data.join("moot.lock.try");
    File::options().create(true).append(true).mode(0o600).open(&file)?;
    fs::remove_file(file)?;
    // The folder can be given to somebody without what is in it.
    match File::options().append(true).open(data.join("server.db")) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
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
