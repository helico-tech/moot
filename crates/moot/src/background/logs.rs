//! `moot logs`: the last matching lines across the files, then each new one. docs/design/log.md, section 2.

use std::collections::VecDeque;
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::{ErrorCode, When};
use moot_server::log::{Level, is_line, read_file, tell};
use moot_server::{Clock, time};
use serde_json::Value;

use crate::cli::Failure;
use crate::project::{Project, cannot_use};
use crate::show::plain;
use crate::{config, help};

const HOMEBREW: &str = "Homebrew:   moot logs --file \"$(brew --prefix)/var/log/moot/moot.log\" 7k2m9xqd";
const SYSTEMD: &str = "systemd:    journalctl -u moot -o cat | grep 7k2m9xqd";
const DOCKER: &str = "Docker:     docker compose logs --no-log-prefix moot | grep 7k2m9xqd";
const KUBERNETES: &str = "Kubernetes: kubectl logs moot-0 | grep 7k2m9xqd";

pub(super) fn command() -> Command {
    let command = Command::new("logs")
        .about("Print the last lines of the server log")
        .arg(
            Arg::new("words")
                .num_args(1..)
                .value_name("word")
                .help("Show lines with all these words or fields, like workspace=1"),
        )
        .arg(
            Arg::new("level")
                .long("level")
                .value_parser(["error", "warn", "info", "debug"])
                .help("Show this level and more serious ones"),
        )
        .arg(
            Arg::new("since")
                .long("since")
                .value_name("when")
                .value_parser(since)
                .help("Show lines since then, like 2h, 3d or 2026-03-12"),
        )
        .arg(
            Arg::new("lines")
                .short('n')
                .value_name("lines")
                .value_parser(clap::value_parser!(usize))
                .default_value("200")
                .help("How many matching lines to show"),
        )
        .arg(
            Arg::new("follow")
                .short('f')
                .long("follow")
                .action(ArgAction::SetTrue)
                .help("Go on over restarts and new files until you press Ctrl+C"),
        )
        .arg(
            Arg::new("file")
                .long("file")
                .value_name("path")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Read another file, or - for a pipe"),
        );
    let details = format!(
        "It reads .moot/moot.log in a project, or log_file in the settings, and the older files too.
For the messages of a channel, use moot read.

Find a request by its number:
  Project:    moot logs 7k2m9xqd
  {HOMEBREW}
  {SYSTEMD}
  {DOCKER}
  {KUBERNETES}
After a restart in Kubernetes, look again with --previous. Only the newest file is there, at most 10 MB."
    );
    help::page(
        command,
        &details,
        &["moot logs push.failed workspace=1", "moot logs -n 50 -f", "moot logs --file - --level warn --since 2h"],
        false,
    )
}

fn since(typed: &str) -> Result<i64, String> {
    time::moment(&When::Text(typed.into()), Clock::default().now().0).map(|t| t.0).map_err(|e| e.message)
}

fn level(word: &str) -> Option<Level> {
    [Level::Error, Level::Warn, Level::Info, Level::Debug]
        .into_iter()
        .find(|level| level.word().eq_ignore_ascii_case(word))
}

/// The two forms differ only in the separator between day and time.
fn stamp(text: &str) -> Option<i64> {
    const FORM: &[u8] = b"0000-00-00T00:00:00.000Z";
    let fits = |(b, &form): (u8, &u8)| match form {
        b'0' => b.is_ascii_digit(),
        b'T' => matches!(b, b' ' | b'T'),
        _ => b == form,
    };
    if text.len() != FORM.len() || !text.bytes().zip(FORM).all(fits) {
        return None;
    }
    let day = time::moment(&When::Text(text[..10].into()), 0).ok()?.0;
    let clock = &text[11..];
    let part = |at, len, limit| clock.get(at..at + len)?.parse::<i64>().ok().filter(|n| (0..limit).contains(n));
    Some(day + part(0, 2, 24)? * 3_600_000 + part(3, 2, 60)? * 60_000 + part(6, 2, 60)? * 1000 + part(9, 3, 1000)?)
}

struct Filter<'a> {
    words: Vec<&'a str>,
    level: Option<Level>,
    since: Option<i64>,
}

impl Filter<'_> {
    fn fits(&self, line: &str) -> bool {
        if self.words.is_empty() && self.level.is_none() && self.since.is_none() {
            return true;
        }
        let recent = |end: Option<i64>, start: Option<&str>| {
            self.since.is_none_or(|since| {
                end.is_some_and(|at| at >= since) || start.and_then(stamp).is_some_and(|at| at >= since)
            })
        };
        let serious = |word| level(word).is_some_and(|level| self.level.is_none_or(|limit| level <= limit));
        if line.starts_with('{') {
            let Ok(json) = serde_json::from_str::<Value>(line) else { return false };
            let Some(end) = json["time"].as_str().and_then(stamp) else { return false };
            return json["event"].as_str().is_some_and(|event| event.contains('.'))
                && json["level"].as_str().is_some_and(serious)
                && recent(Some(end), json["since"].as_str())
                && self.words.iter().all(|word| match word.split_once('=') {
                    Some((name, value)) => json
                        .get(name)
                        .is_some_and(|v| v == value || v.as_number().is_some_and(|n| n.to_string() == value)),
                    None => line.contains(word),
                });
        }
        let start = line.split_once(" since=\"").and_then(|(_, rest)| rest.split_once('"')).map(|(time, _)| time);
        // `journalctl -o cat` has already taken the time off a text line.
        let (end, rest) = if is_line(line) {
            let Some(at) = line.get(..24).and_then(stamp) else { return false };
            (Some(at), &line[24..])
        } else {
            (None, line)
        };
        let mut parts = rest.split_ascii_whitespace();
        parts.next().is_some_and(serious)
            && parts.next().is_some_and(|event| event.contains('.'))
            && recent(end, start)
            && self.words.iter().all(|word| {
                if word.contains('=') {
                    line.split_ascii_whitespace().any(|field| field == *word)
                } else {
                    line.contains(word)
                }
            })
    }
}

pub(super) fn run(args: &ArgMatches) -> Result<(), Failure> {
    let filter = Filter {
        words: args.get_many::<String>("words").into_iter().flatten().map(String::as_str).collect(),
        level: args.get_one::<String>("level").and_then(|word| level(word)),
        since: args.get_one::<i64>("since").copied(),
    };
    let follow = args.get_flag("follow");
    let n = args.get_one::<usize>("lines").copied().unwrap_or_default();
    let mut reader = Reader { filter, last: VecDeque::new(), limit: Some(n), partial: Vec::new() };
    let (path, project) = if let Some(path) = args.get_one::<PathBuf>("file") {
        (path.clone(), false)
    } else if let Some(project) = Project::find()? {
        (project.log(), true)
    } else if let Some(file) = config::look(args, config::For::Logs)?.config.log_file {
        (file, false)
    } else {
        tell(if std::env::var_os("KUBERNETES_SERVICE_HOST").is_some() {
            KUBERNETES
        } else if Path::new("/.dockerenv").exists() {
            DOCKER
        } else if cfg!(target_os = "macos") {
            HOMEBREW
        } else {
            SYSTEMD
        });
        return Ok(());
    };
    let result = if path == Path::new("-") {
        if follow {
            reader.limit = None;
        }
        reader.copy(&mut io::stdin().lock(), true).and_then(|()| reader.show())
    } else {
        reader.files(&path, follow)
    };
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let why = if project {
                "There is no log yet. moot start makes it.".into()
            } else {
                format!("There is no log at {}.", path.display())
            };
            Err(Failure::here(ErrorCode::NotFound, why))
        }
        Err(e) => Err(cannot_use(&path, e)),
    }
}

struct Reader<'a> {
    filter: Filter<'a>,
    last: VecDeque<String>,
    /// `None` after printing the last lines: from then on print each one at once.
    limit: Option<usize>,
    partial: Vec<u8>,
}

impl Reader<'_> {
    fn show(&mut self) -> io::Result<()> {
        if self.last.is_empty() && self.limit.is_some_and(|n| n > 0) {
            tell("No line fits.");
        }
        let mut out = io::stdout().lock();
        for line in self.last.drain(..) {
            writeln!(out, "{}", plain(&line))?;
        }
        self.limit = None;
        out.flush()
    }

    /// Keep a partial line until the next read, but never let a file or pipe with no newline fill memory.
    fn copy(&mut self, input: &mut impl BufRead, last: bool) -> io::Result<()> {
        const LONGEST: usize = 1 << 20;
        loop {
            let bytes = input.fill_buf()?;
            let end = bytes.iter().position(|&b| b == b'\n');
            let len = end.unwrap_or(bytes.len());
            let take = len.min((LONGEST + 1).saturating_sub(self.partial.len()));
            self.partial.extend_from_slice(&bytes[..take]);
            input.consume(len + usize::from(end.is_some()));
            if end.is_none() {
                if len != 0 {
                    continue;
                }
                if !last || self.partial.is_empty() {
                    break;
                }
            }
            if self.partial.len() > LONGEST {
                self.partial.truncate(LONGEST);
                self.partial.extend_from_slice(b"...");
            }
            let line = String::from_utf8_lossy(&self.partial);
            if self.filter.fits(&line) {
                match self.limit {
                    Some(0) => (),
                    Some(n) => {
                        if self.last.len() == n {
                            self.last.pop_front();
                        }
                        self.last.push_back(line.into_owned());
                    }
                    None => writeln!(io::stdout().lock(), "{}", plain(&line))?,
                }
            }
            self.partial.clear();
        }
        Ok(())
    }

    fn files(&mut self, path: &Path, follow: bool) -> io::Result<()> {
        let mut files = newer(path, None)?;
        let Some(mut log) = files.pop() else { return Err(ErrorKind::NotFound.into()) };
        for mut old in files {
            self.copy(&mut old, true)?;
        }
        self.copy(&mut log, !follow)?;
        self.show()?;
        if !follow {
            return Ok(());
        }
        loop {
            sleep(Duration::from_millis(200));
            self.copy(&mut log, false)?;
            let open = log.get_ref().metadata()?;
            let now = match fs::symlink_metadata(path) {
                Ok(now) => now,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if !same(&open, &now) {
                for next in newer(path, Some(&open))? {
                    self.copy(&mut log, true)?;
                    log = next;
                }
            }
        }
    }
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// A fast log may turn several times while the reader sleeps. Pick up the intervening files too.
fn newer(path: &Path, mut open: Option<&Metadata>) -> io::Result<Vec<BufReader<File>>> {
    let mut files = Vec::new();
    for n in 0..5 {
        let mut name = path.to_path_buf();
        if n != 0 {
            name.as_mut_os_string().push(format!(".{n}"));
        }
        let file = match read_file(&name) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound && n == 0 && open.is_some() => break,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let about = file.metadata()?;
        if open.is_some_and(|old| same(old, &about)) {
            open = None;
            break;
        }
        files.push(BufReader::new(file));
    }
    // The open file was removed, not turned. Don't print its predecessors again.
    if open.is_some() {
        files.truncate(1);
    }
    files.reverse();
    Ok(files)
}
