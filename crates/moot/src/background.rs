//! The moot of a project folder: `moot init` makes its `.moot`, and `start`, `stop`, `status` and `logs` are about the server
//! there. contract.md, section 1, "In a project folder". No signal is sent and no number of a process is used.

use std::fs::{self, DirBuilder, File};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::ErrorCode;
use moot_server::log::{is_line, tell};
use moot_server::settings::{ALL, Setting};
use moot_server::{VERSION, auth};
use serde_json::{Value, json};

use crate::cli::{self, Address, Client, Failure};
use crate::help;
use crate::links;
use crate::project::{Held, Project, Where, cannot_use, first_line, is_taken};
use crate::serve::{LISTENING, home};
use crate::show::plain;

/// How long `stop` waits.
const PATIENCE: Duration = Duration::from_secs(15);
/// `start` puts a longer log aside.
// shortcut: only at a start, upgrade when a server that nobody restarts fills a disk
const LONG_LOG: u64 = 1_000_000;

pub fn commands() -> [Command; 5] {
    let follow = Arg::new("follow").short('f').long("follow").action(ArgAction::SetTrue);
    let follow = follow.help("Go on until you press Ctrl+C");
    [
        help::page(
            Command::new("init").about("Create a moot for the project in this folder"),
            "It makes the folder .moot, with a port of its own. It starts nothing.",
            &["moot init"],
            false,
        ),
        help::page(
            Command::new("start").about("Start the moot of this project, in the background"),
            "",
            &["moot start"],
            false,
        ),
        help::page(Command::new("stop").about("Stop the moot of this project"), "", &["moot stop"], false),
        help::page(
            Command::new("status").about("Show whether the moot of this project runs, and where"),
            "",
            &["moot status"],
            false,
        ),
        help::page(
            Command::new("logs").about("Print what the server of this project says").arg(follow),
            "For the messages of a channel, use moot read.",
            &["moot logs -f"],
            false,
        ),
    ]
}

/// `None`: it is not one of these.
pub fn run(name: &str, args: &ArgMatches) -> Option<ExitCode> {
    let command: fn(&ArgMatches) -> Result<(), Failure> = match name {
        "init" => |_| init(),
        "start" => |_| start(),
        "stop" => |_| stop(),
        "status" => |_| status(),
        "logs" => |args| logs(args.get_flag("follow")),
        _ => return None,
    };
    Some(match command(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => failure.print(false),
    })
}

fn say(line: &str) {
    let _ = writeln!(io::stdout(), "{line}");
}

fn init() -> Result<(), Failure> {
    let here = std::env::current_dir().map_err(|e| cannot_use(Path::new("."), e))?;
    let folder = Project::of(&here);
    let is_new = match DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => true,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
        Err(e) => return Err(cannot_use(&folder, e)),
    };
    let project = Project::checked(folder)?;
    make(&project.folder.join(".gitignore"), 0o666, || Ok("*\n".into()))?;
    make(&project.file(), 0o600, || Ok(format!("addr = \"127.0.0.1:{}\"\n", free_port(&here)?)))?;
    let addr = project.address()?;
    say(&format!("The moot of this project is in {}", project.folder.display()));
    say(&format!("moot start runs it at {}", home(None, &addr)));
    if is_new {
        tell(
            "Git skips .moot, other tools do not. Keep this folder out of iCloud, Dropbox and network shares, and put .moot in \
             .dockerignore.",
        );
    }
    Ok(())
}

/// Makes a file, when it is not there.
fn make(file: &Path, mode: u32, text: impl FnOnce() -> Result<String, Failure>) -> Result<(), Failure> {
    if fs::symlink_metadata(file).is_ok() {
        return Ok(());
    }
    let text = text()?;
    let made = File::options().write(true).create_new(true).mode(mode).open(file);
    made.and_then(|mut file| file.write_all(text.as_bytes())).map_err(|e| cannot_use(file, e))
}

/// From a place that follows from the path, so that projects which do not run now rarely get the same.
fn free_port(folder: &Path) -> Result<u16, Failure> {
    let [first, second, ..] = auth::hash(&folder.to_string_lossy());
    let from = u16::from_be_bytes([first, second]) % 10_000;
    let mut all = (0..10_000).map(|n| 20_000 + (from + n) % 10_000);
    all.find(|port| !is_taken(*port))
        .ok_or_else(|| Failure::here(ErrorCode::Unavailable, "Every port from 20000 to 29999 is taken."))
}

/// The one that a command is about. `add`: what more to say when there is none.
fn here(add: &str) -> Result<Project, Failure> {
    let none = || Failure::here(ErrorCode::NotFound, format!("There is no .moot here or in a folder above.{add}"));
    Project::find()?.ok_or_else(none)
}

fn start() -> Result<(), Failure> {
    let project = here(" moot init makes one. If Homebrew runs your moot: brew services start moot")?;
    loop {
        match project.server()? {
            Some(Held { addr: Some(addr), .. }) => return already(addr),
            // It is starting, or ending.
            Some(_) => sleep(Duration::from_millis(100)),
            None => {
                if let Some(home) = launch(&project)? {
                    say(&format!("moot runs at {home}"));
                    match Where::project(project).and_then(|place| links::new_setup_link(&place)) {
                        Ok(Some(link)) => say(&format!("Set up moot: {link}")),
                        Ok(None) => {}
                        // It runs all the same.
                        Err(failure) => drop(failure.print(false)),
                    }
                    return Ok(());
                }
            }
        }
    }
}

fn already(addr: SocketAddr) -> Result<(), Failure> {
    say(&format!("moot already runs at {}", home(None, &addr.to_string())));
    if addr.ip().is_loopback()
        && let Ok(info) = ask(addr)
    {
        other_version(&info);
    }
    Ok(())
}

/// Runs `moot serve` until it listens: where that is. `None`: another server was first.
fn launch(project: &Project) -> Result<Option<String>, Failure> {
    // Here it is a usage error. The server would only write it down.
    project.address()?;
    let file = project.log();
    let failed = |e| cannot_use(&file, e);
    if fs::metadata(&file).is_ok_and(|about| about.len() > LONG_LOG) {
        fs::rename(&file, file.with_extension("log.1")).map_err(failed)?;
    }
    let mut log = File::options().read(true).append(true).create(true).mode(0o600).open(&file).map_err(failed)?;
    let before = log.metadata().map_err(failed)?.len();

    let program = std::env::current_exe().map_err(|e| cannot_use(Path::new("moot"), e))?;
    let mut serve = std::process::Command::new(&program);
    serve.arg("serve").current_dir(project.folder.parent().unwrap_or(&project.folder));
    // Whoever has these in a shell means another server.
    for name in ALL.iter().flat_map(Setting::variables).chain(["MOOT_CONFIG".into()]) {
        serve.env_remove(name);
    }
    serve.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(log.try_clone().map_err(failed)?);
    // Out of reach of Ctrl+C, and of a terminal that closes.
    serve.process_group(0);
    let mut serve = serve.spawn().map_err(|e| cannot_use(&program, e))?;

    let said = serve.stdout.take().into_iter().flat_map(|out| BufReader::new(out).lines()).map_while(Result::ok);
    for line in said {
        if let Some(home) = line.strip_prefix(LISTENING) {
            return Ok(Some(home.into()));
        }
    }
    let ended = serve.wait().map_err(|e| cannot_use(&program, e))?;
    if project.server()?.is_some() {
        return Ok(None);
    }
    let mut why = Vec::new();
    log.seek(SeekFrom::Start(before)).and_then(|_| log.read_to_end(&mut why)).map_err(failed)?;
    let why = String::from_utf8_lossy(&why);
    // What it says to a person stands behind the lines of its log.
    let mut why: Vec<_> = why.lines().filter(|line| !is_line(line)).map(str::to_string).collect();
    let last = why.pop().unwrap_or_else(|| format!("moot did not start ({ended})."));
    Err(Failure::here(ErrorCode::Internal, last).after(why))
}

fn stop() -> Result<(), Failure> {
    let project = here(" If Homebrew runs your moot: brew services stop moot")?;
    let file = project.stop();
    let since = Instant::now();
    let mut told: Option<String> = None;
    while let Some(held) = project.server()? {
        match (&told, held.run) {
            (None, Some(run)) => {
                let made = File::options().write(true).create(true).truncate(true).mode(0o600).open(&file);
                made.and_then(|mut file| writeln!(file, "{run}")).map_err(|e| cannot_use(&file, e))?;
                told = Some(run);
            }
            // Somebody has started another one since.
            (Some(told), Some(run)) if *told != run => break,
            _ => {}
        }
        if since.elapsed() > PATIENCE {
            let text = "moot still runs after 15 seconds. It stops as soon as it can. One that was started with --data does \
                        not hear this: press Ctrl+C in its terminal.";
            return Err(Failure::here(ErrorCode::Unavailable, text));
        }
        sleep(Duration::from_millis(50));
    }
    let Some(told) = told else {
        say("moot does not run here.");
        return Ok(());
    };
    // Not that of somebody who is stopping the next one.
    if first_line(&file).is_ok_and(|line| line.as_ref() == Some(&told)) {
        let _ = fs::remove_file(&file);
    }
    say("moot stopped.");
    Ok(())
}

fn status() -> Result<(), Failure> {
    let project = here(" If Homebrew runs your moot: brew services info moot")?;
    let data = || say(&format!("Its data is in {}", project.data().display()));
    // Somebody typed another address than one of this machine. A command does not ask there, but this one knows where it runs.
    if let Some(Held { addr: Some(addr), .. }) = project.server()?
        && !addr.ip().is_loopback()
    {
        say(&format!("moot runs at {}", home(None, &addr.to_string())));
        data();
        return Ok(());
    }
    let addr = project.running()?;
    let info = ask(addr)?;
    let version = plain(info["version"].as_str().unwrap_or_default());
    say(&format!("moot {version} runs at {}", home(None, &addr.to_string())));
    data();
    if info["needs_setup"] == true {
        tell("Nobody has set it up yet. moot setup-link makes the link.");
    }
    other_version(&info);
    Ok(())
}

/// What the server that listens here says of itself.
fn ask(addr: SocketAddr) -> Result<Value, Failure> {
    let client = Client::new(Address::here(addr), None)?;
    cli::wait_for(client.call("server.info", &json!({})))
}

fn other_version(info: &Value) {
    if info["version"] != VERSION {
        tell(format_args!("This program is moot {VERSION}. To run that one: moot stop, then moot start."));
    }
}

fn logs(follow: bool) -> Result<(), Failure> {
    let file = here("")?.log();
    let mut log = BufReader::new(File::open(&file).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Failure::here(ErrorCode::NotFound, "There is no log yet. moot start makes it."),
        _ => cannot_use(&file, e),
    })?);
    let mut line = Vec::new();
    loop {
        // When the reader is gone there is nothing more to do.
        if copy(&mut log, &mut line, !follow).is_err() || !follow {
            return Ok(());
        }
        sleep(Duration::from_millis(200));
        let which = |about: fs::Metadata| (about.dev(), about.ino());
        let (Ok(now), Ok(open)) = (fs::metadata(&file).map(which), log.get_ref().metadata().map(which)) else {
            continue;
        };
        // A start put it aside, after the last server had ended.
        if now != open
            && let Ok(next) = File::open(&file)
        {
            let _ = copy(&mut log, &mut line, true);
            log = BufReader::new(next);
        }
    }
}

/// Prints the lines that are there. The log may have come with somebody else's project, so it does nothing to the terminal. `line`:
/// one that has no end yet, which is printed when it has one, or when it is the `last`.
fn copy(log: &mut impl BufRead, line: &mut Vec<u8>, last: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    while log.read_until(b'\n', line)? > 0 && line.ends_with(b"\n") {
        line.pop();
        writeln!(out, "{}", plain(&String::from_utf8_lossy(line)))?;
        line.clear();
    }
    if last && !line.is_empty() {
        writeln!(out, "{}", plain(&String::from_utf8_lossy(line)))?;
        line.clear();
    }
    out.flush()
}
