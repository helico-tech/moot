//! moot's log: one table of events, and one way out. docs/design/log.md says what each event is and what to do about it.
//!
//! A line is a row of the table with its fields. No field can hold what somebody wrote: a `String` does not fit in any.
//!
//! ```compile_fail,E0597
//! let text = String::from("private words");
//! let (workspace, status, cause) = (1, None, None);
//! moot_server::log::event::push::failed { workspace, service: Some(&text), reason: "gone", status, cause }.log();
//! ```
//! ```
//! let text = "fcm.googleapis.com";
//! let (workspace, status, cause) = (1, None, None);
//! moot_server::log::event::push::failed { workspace, service: Some(&text), reason: "gone", status, cause }.log();
//! ```

pub mod disk;
mod files;
mod request;
mod table;
mod temporary;
mod values;

use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::fmt::{self, Display, Write as _};
use std::fs::File;
use std::io::{self, IsTerminal, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use moot_api::{Number, Time};

use crate::time::{DAY, civil};
pub use files::LogFile;
use files::Output;
pub(crate) use request::inside;
pub use request::{
    Access, HeldBy, Request, Turn, again, apart, failed, now, number, on_a_thread, refused, spawn, via, whole, within,
};
pub use table::{PARTS, event};
use temporary::Control;
pub use temporary::effective;
pub(crate) use temporary::{change, change_turn};
pub use values::{Cause, Host, Own, Value, Who, no_answer};

/// How much it matters: docs/design/log.md, section 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Something is broken or lost, and a person has to act.
    Error,
    /// It went wrong once, or will if this goes on.
    Warn,
    /// What a host wants to find later.
    Info,
    /// Each request, push, webhook and stream.
    Debug,
}

impl Level {
    const ALL: [Self; 4] = [Self::Error, Self::Warn, Self::Info, Self::Debug];

    pub fn word(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    /// As the journal of systemd counts them.
    fn number(self) -> u8 {
        match self {
            Self::Error => 3,
            Self::Warn => 4,
            Self::Info => 6,
            Self::Debug => 7,
        }
    }

    /// The colour in a terminal.
    fn colour(self) -> &'static str {
        match self {
            Self::Error => "\x1b[31m",
            Self::Warn => "\x1b[33m",
            Self::Info | Self::Debug => "\x1b[2m",
        }
    }
}

/// The setting `log`: how much each part says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Levels([Level; PARTS.len()]);

impl Default for Levels {
    fn default() -> Self {
        Self([Level::Info; PARTS.len()])
    }
}

impl Levels {
    /// `info,push=debug`. A word alone is for all parts that are not named, wherever it stands. One that moot does not know is an error, and never silence.
    pub fn read(text: &str) -> Result<Self, String> {
        Self::with_others(text, Level::Info)
    }

    /// Only the parts asked for should change, even if the setting is quieter than info.
    pub(crate) fn extra(text: &str) -> Result<Self, String> {
        Self::with_others(text, Level::Error)
    }

    fn with_others(text: &str, mut others: Level) -> Result<Self, String> {
        let level = |word: &str| {
            let found = Level::ALL.into_iter().find(|one| one.word().eq_ignore_ascii_case(word));
            found.ok_or_else(|| format!("{} is no level. Write error, warn, info or debug", shown(word)))
        };
        let mut named = Vec::new();
        for one in text.split(',').map(str::trim) {
            match one.split_once('=').map(|(part, word)| (part.trim(), word.trim())) {
                None => others = level(one)?,
                Some((part, word)) => {
                    let place = PARTS.iter().position(|name| name.eq_ignore_ascii_case(part));
                    let place =
                        place.ok_or_else(|| format!("{} is no part. There are {}", shown(part), PARTS.join(", ")))?;
                    named.push((place, level(word)?));
                }
            }
        }
        let mut all = [others; PARTS.len()];
        for (place, level) in named {
            all[place] = level;
        }
        Ok(Self(all))
    }
}

/// What somebody typed for one of ours, so that they find it again.
fn shown(word: &str) -> String {
    let short: String = word.chars().take(20).collect();
    format!("\"{}\"", short.escape_debug())
}

/// What an event is, whatever its fields are.
pub struct Row {
    /// Its place in [`PARTS`].
    part: usize,
    pub event: &'static str,
    /// The sentence. Always the same, so it can be searched for.
    pub says: &'static str,
    pub level: Level,
    /// The fields that make it the same again. `None`: nothing holds it back but the 60 lines a minute.
    per: Option<&'static [&'static str]>,
    /// Whether each has its line, though it has a key. Somebody may quote the number of one.
    each: bool,
    /// Whether not even the 60 lines a minute hold it back. Only for what nobody can do without a key: else a stranger fills the log.
    all: bool,
}

type Field = (&'static str, Value);

/// Since then, in milliseconds.
pub fn ms(since: Instant) -> f64 {
    ms_of(since.elapsed())
}

fn ms_of(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

/// How many lines can wait for the thread that writes.
const ROOM: usize = 8192;
/// How many of those are there for `debug`, so that all others always get in.
const ROOM_FOR_DEBUG: usize = ROOM - 1000;
/// How many keys moot holds. What does not fit counts as `others`.
const KEYS: usize = 1000;
/// How many lines one event may write in a minute, whatever its keys are.
const LINES_A_MINUTE: u32 = 60;
/// How many different problems of one event are kept.
const PROBLEMS: usize = 50;
/// The numbers of how many requests each of them has.
const NUMBERS: usize = 20;
/// The longest text in a field, in characters.
const LONGEST: usize = 2000;
/// These say where something happened. A line that counts has one only when all that it counts happened there.
const WHERE: [&str; 11] =
    ["op", "workspace", "webhook", "user", "account", "token", "file", "seq", "ip", "page", "answer_request"];

/// The one that writes. Every program has one, and each test its own.
pub struct Log {
    json: bool,
    colour: bool,
    /// Whether it goes to the journal of systemd, which has a time and wants the level in front.
    journal: bool,
    /// A minute. Shorter in a test.
    minute: Duration,
    control: Control,
    not_written: AtomicBool,
    held: Mutex<Held>,
    to: SyncSender<Line>,
    /// How many lines are in the queue, and how many did not get in.
    waiting: AtomicUsize,
    lost: AtomicU64,
    /// Since the start. Unlike `lost`, these never go back to zero after a report.
    lost_total: AtomicU64,
    lines: [AtomicU64; Level::ALL.len()],
}

enum Line {
    Text(String),
    /// Something is held back that had no line, so the thread has to look at the clock from now on.
    Wake,
    /// All that is held back goes out, and then whoever sent this hears it.
    End(SyncSender<()>),
}

/// What is held back. Nothing in it grows with what a stranger sends.
#[derive(Default)]
struct Held {
    newest: i64,
    same: HashMap<String, Same>,
    events: HashMap<&'static str, Event>,
}

/// The same again: how often since then, and the fields of the last one.
struct Same {
    row: &'static Row,
    /// `count`, or `others` for those without a place of their own.
    name: &'static str,
    since: (Instant, SystemTime),
    wait: Duration,
    count: u64,
    last: String,
}

/// What one event did in this minute, and its problems.
#[derive(Default)]
struct Event {
    minute: Option<Instant>,
    lines: u32,
    problems: VecDeque<Problem>,
}

/// What went wrong since the start: one for the same event with the same key. For `server.list_problems`.
#[derive(Debug, Clone)]
pub struct Problem {
    pub event: &'static str,
    pub says: &'static str,
    pub level: Level,
    key: String,
    /// Its place in the newest-first list, also when the same problem happens again.
    pub(crate) seq: i64,
    pub first: SystemTime,
    pub last: SystemTime,
    pub count: u64,
    /// The fields of the last one, as in the form for people.
    pub fields: String,
    /// Of the last requests that it happened to, the newest at the end. Somebody may have been told one.
    pub requests: VecDeque<Number>,
}

impl From<Problem> for moot_api::Problem {
    fn from(one: Problem) -> Self {
        let at = |t: SystemTime| {
            Time(i64::try_from(t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()).unwrap_or(i64::MAX))
        };
        Self {
            event: one.event.into(),
            level: one.level.word().into(),
            first_at: at(one.first),
            last_at: at(one.last),
            count: one.count,
            line: format!("{}{}", one.says, one.fields),
            requests: one.requests.into(),
        }
    }
}

/// How the log is.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub levels: Levels,
    pub json: bool,
    /// From when on something is slow. `None`: never.
    pub slow: Option<Duration>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { levels: Levels::default(), json: false, slow: Some(Duration::from_secs(1)) }
    }
}

static LOG: OnceLock<Arc<Log>> = OnceLock::new();

/// Without a file, or at a terminal, lines go to stderr. A second start does nothing.
#[allow(clippy::disallowed_methods)] // One of the two places where moot writes to stderr.
pub fn start(settings: Settings, file: Option<LogFile>) -> io::Result<()> {
    let is_terminal = io::stderr().is_terminal();
    let form = Form {
        colour: file.is_none()
            && is_terminal
            && !settings.json
            && std::env::var_os("NO_COLOR").is_none_or(|no| no.is_empty()),
        journal: file.is_none() && is_the_journal(),
        minute: Duration::from_secs(60),
    };
    if !start_to(settings, form, Output::new(Box::new(io::stderr()), file, is_terminal))? {
        return Ok(());
    }
    // It fails when there is an ear already, and there is none.
    let _ = tracing::subscriber::set_global_default(Libraries);
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map_or_else(|| Own::place("elsewhere", 0), |at| Own::place(at.file(), at.line()));
        // Only what stands in the code as it is. A text that was put together can have a part of a message in it.
        let said = info.payload().downcast_ref::<&'static str>().copied();
        event::server::panic { at, said }.log();
    }));
    Ok(())
}

/// The same, to elsewhere, and without what a panic says. For a test, which looks what was written.
pub fn start_in_a_test(settings: Settings, out: Box<dyn Write + Send>) -> io::Result<()> {
    let form = Form { colour: false, journal: false, minute: Duration::from_secs(60) };
    start_to(settings, form, Output::new(out, None, false)).map(drop)
}

/// Whether it is the first one.
fn start_to(settings: Settings, form: Form, out: Output) -> io::Result<bool> {
    // A second writer would turn the same files, even if it lost the race to set LOG.
    static START: Mutex<()> = Mutex::new(());
    let _guard = START.lock().unwrap_or_else(PoisonError::into_inner);
    if LOG.get().is_some() {
        return Ok(false);
    }
    Ok(LOG.set(Log::new(settings, form, out)?).is_ok())
}

/// Waits until everything that was said is written, for so long at most. The log goes on after it.
pub fn flush(most: Duration) {
    if let Some(log) = LOG.get() {
        log.flush(most);
    }
}

pub(crate) fn line_counts() -> ([(Level, u64); Level::ALL.len()], u64) {
    let log = LOG.get();
    let lines = Level::ALL.map(|level| (level, log.map_or(0, |log| log.lines[level as usize].load(Relaxed))));
    (lines, log.map_or(0, |log| log.lost_total.load(Relaxed)))
}

/// The log file is away. There is no problem if none was requested.
pub fn not_written() -> bool {
    LOG.get().is_some_and(|log| log.not_written.load(Relaxed))
}

/// What went wrong since the start, newest first, whatever the levels are.
pub fn problems() -> Vec<Problem> {
    LOG.get().map(|log| log.problems()).unwrap_or_default()
}

/// Says something to the person at the terminal, as a command does. It is no line of the log.
#[allow(clippy::disallowed_methods)] // One of the two places where moot writes to stderr.
pub fn tell(line: impl Display) {
    // Not `eprintln!`, which panics when nobody reads it any more.
    let _ = writeln!(io::stderr(), "{line}");
}

/// Whether a text is a line of the log, in either form, and not a sentence for a person.
pub fn is_line(text: &str) -> bool {
    let of = |event: Option<&str>| {
        let is_word = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        event.and_then(|event| event.split_once('.')).is_some_and(|(part, name)| PARTS.contains(&part) && is_word(name))
    };
    // The writer reads just the header before deciding whether it may rotate a file.
    let (stamp, level, event) = if let Some(json) = text.strip_prefix(r#"{"time":""#) {
        let Some((stamp, rest)) = json.split_once(r#"","level":""#) else { return false };
        let Some((level, rest)) = rest.split_once(r#"","event":""#) else { return false };
        (stamp, Some(level), rest.split_once(r#"","message":""#).map(|(event, _)| event))
    } else {
        let Some((stamp, rest)) = text.split_at_checked(24) else { return false };
        let mut words = rest.split_ascii_whitespace();
        (stamp, words.next(), words.next())
    };
    let pattern = b"0000-00-00T00:00:00.000Z";
    stamp.len() == pattern.len()
        && stamp.bytes().zip(pattern).all(|(byte, expected)| match expected {
            b'0' => byte.is_ascii_digit(),
            b'T' => matches!(byte, b' ' | b'T'),
            _ => byte == *expected,
        })
        && level.is_some_and(|word| Level::ALL.iter().any(|one| one.word().eq_ignore_ascii_case(word)))
        && of(event)
}

/// The variable alone does not say it: a program inherits it, also when its stderr goes elsewhere.
#[allow(clippy::disallowed_methods)] // It only looks at it.
fn is_the_journal() -> bool {
    let Ok(said) = std::env::var("JOURNAL_STREAM") else { return false };
    let about = io::stderr().as_fd().try_clone_to_owned().and_then(|fd| File::from(fd).metadata());
    about.is_ok_and(|about| said == format!("{}:{}", about.dev(), about.ino()))
}

/// How the lines look, which nobody sets.
struct Form {
    colour: bool,
    journal: bool,
    minute: Duration,
}

impl Log {
    /// With a thread of its own, so that nobody waits for whoever reads the lines.
    fn new(settings: Settings, form: Form, out: Output) -> io::Result<Arc<Self>> {
        let (to, take) = sync_channel(ROOM);
        let Form { colour, journal, minute } = form;
        let log = Arc::new(Self {
            json: settings.json,
            colour,
            journal,
            minute,
            control: Control::new(settings),
            not_written: AtomicBool::new(false),
            held: Mutex::default(),
            to,
            waiting: AtomicUsize::new(0),
            lost: AtomicU64::new(0),
            lost_total: AtomicU64::new(0),
            lines: Default::default(),
        });
        let own = log.clone();
        thread::Builder::new().name("log".into()).spawn(move || own.write_all(&take, out))?;
        Ok(log)
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn problems(&self) -> Vec<Problem> {
        let mut problems: Vec<_> =
            self.held().events.values().flat_map(|event| event.problems.iter().cloned()).collect();
        problems.sort_unstable_by_key(|one| Reverse(one.seq));
        problems
    }

    fn is_on(&self, row: &Row) -> bool {
        // On a full disk this line can be the only record of the change.
        row.event == "server.log_changed" || row.level <= self.effective().levels.0[row.part]
    }

    /// Whether anybody hears of it: a problem is kept also when it has no line.
    fn wants(&self, row: &Row) -> bool {
        self.is_on(row) || row.level <= Level::Warn
    }

    fn write(&self, row: &'static Row, mut fields: Vec<Field>) {
        fields.retain(|(_, value)| !matches!(value, Value::None));
        let one = now();
        // Work that nobody waits for says itself what it is.
        let request = one.as_ref().filter(|one| !one.is_behind).map(|one| one.what);
        let number = one.as_ref().and_then(|one| one.number());
        // What the event says itself comes first.
        let add = |fields: &mut Vec<Field>, name: &'static str, value: Value| {
            if !matches!(value, Value::None) && !fields.iter().any(|(one, _)| *one == name) {
                fields.push((name, value));
            }
        };
        if let Some(one) = &request {
            add(&mut fields, "op", one.op.into());
            add(&mut fields, "workspace", one.workspace.into());
        }
        // Nobody has asked for a `debug` line to be held back.
        if row.level < Level::Debug && !self.goes_out(row, &fields, number) {
            return;
        }
        if let Some(one) = &request {
            add(&mut fields, "via", one.via.into());
            // Who asks for what, all day, is nobody's business: only when it went wrong. And never beside an address.
            let has_somebody = fields.iter().any(|(_, value)| matches!(value, Value::Who(_) | Value::Ip(_)));
            if row.level <= Level::Warn && !has_somebody {
                add(&mut fields, "user", one.user.into());
                add(&mut fields, "account", one.account.into());
            }
        }
        if row.event.starts_with("push.")
            && let Some(seq) = one.as_ref().and_then(|one| one.seq())
        {
            add(&mut fields, "seq", seq.into());
        }
        // It would lead from an address to a person who stands in another line.
        if !fields.iter().any(|(_, value)| matches!(value, Value::Who(Who::Ip(_)) | Value::Ip(_))) {
            add(&mut fields, "request", number.into());
        }
        let line = self.whole(row, &self.all(&fields, self.json));
        let room = if row.level == Level::Debug { ROOM_FOR_DEBUG } else { ROOM };
        // Counted before it goes in: the thread that writes may take it out at once.
        if self.waiting.fetch_add(1, Relaxed) >= room || self.to.try_send(Line::Text(line)).is_err() {
            self.waiting.fetch_sub(1, Relaxed);
            self.lost.fetch_add(1, Relaxed);
            self.lost_total.fetch_add(1, Relaxed);
        } else {
            self.lines[row.level as usize].fetch_add(1, Relaxed);
        }
    }

    fn all(&self, fields: &[Field], json: bool) -> String {
        let mut line = String::with_capacity(120);
        fields.iter().for_each(|(name, value)| put(&mut line, json, name, value));
        line
    }

    /// The fields that are true of all that a line counts.
    fn shared(&self, row: &Row, fields: &[Field]) -> String {
        let per = row.per.unwrap_or_default();
        let mut line = String::with_capacity(120);
        for (name, value) in fields {
            if *name != "user" && (per.contains(name) || !WHERE.contains(name)) {
                put(&mut line, self.json, name, value);
            }
        }
        line
    }

    /// Whether it has a line of its own now. It also notes a problem, whatever the levels are.
    fn goes_out(&self, row: &'static Row, fields: &[Field], number: Option<Number>) -> bool {
        let mut key = row.event.to_string();
        for by in row.per.unwrap_or_default() {
            // Between two of them something that no value has.
            key.push('\n');
            if let Some((_, value)) = fields.iter().find(|(name, _)| name == by) {
                put(&mut key, false, "", value);
            }
        }
        let now = (Instant::now(), SystemTime::now());
        let mut held = self.held();
        if row.level <= Level::Warn {
            held.note(row, &key, now.1, fields, number);
        }
        let Held { same, events, .. } = &mut *held;
        let event = events.entry(row.event).or_default();
        if !self.is_on(row) {
            return false;
        }
        if row.all {
            return true;
        }
        let holds = row.per.is_some() && !row.each;
        if holds && let Some(one) = same.get_mut(&key) {
            one.count += 1;
            one.last = self.shared(row, fields);
            return false;
        }
        let new = |name| Same { row, name, since: now, wait: self.minute, count: 0, last: String::new() };
        if !event.has_room(now.0, self.minute) || (holds && same.len() >= KEYS) {
            let sleeps = same.is_empty();
            same.entry(format!("{} others", row.event)).or_insert_with(|| new("others")).count += 1;
            if sleeps {
                // In a full queue is something else that wakes it.
                let _ = self.to.try_send(Line::Wake);
            }
            return false;
        }
        event.lines += 1;
        if holds {
            same.insert(key, new("count"));
        }
        true
    }

    /// The lines that count and are due by now. `all`: also the others.
    fn due(&self, all: bool) -> Vec<String> {
        let mut lines = Vec::new();
        let mut held = self.held();
        let Held { same, events, .. } = &mut *held;
        same.retain(|_, one| {
            if !all && one.since.0.elapsed() < one.wait {
                return true;
            }
            // It did not come again.
            if one.count == 0 {
                return false;
            }
            let now = (Instant::now(), SystemTime::now());
            let event = events.entry(one.row.event).or_default();
            // The line of the others is one a minute by itself.
            if one.name == "count" && !all {
                if !event.has_room(now.0, self.minute) {
                    return true;
                }
                event.lines += 1;
            }
            let mut fields = std::mem::take(&mut one.last);
            let count = Value::Number(i64::try_from(one.count).unwrap_or(i64::MAX));
            put(&mut fields, self.json, one.name, &count);
            word(&mut fields, self.json, "since", &Stamp(one.since.1, self.json).to_string());
            lines.push(self.whole(one.row, &fields));
            self.lines[one.row.level as usize].fetch_add(1, Relaxed);
            (one.since, one.count, one.wait) = (now, 0, (one.wait * 10).min(self.minute * 60));
            true
        });
        lines
    }

    fn whole(&self, row: &Row, fields: &str) -> String {
        let mut line = String::with_capacity(fields.len() + 160);
        let (level, event, says, now) = (row.level, row.event, row.says, SystemTime::now());
        // Writing into a `String` cannot fail.
        let _ = if self.journal { write!(line, "<{}>", level.number()) } else { Ok(()) };
        let _ = if self.json {
            let (time, level) = (Stamp(now, true), level.word());
            writeln!(line, r#"{{"time":"{time}","level":"{level}","event":"{event}","message":"{says}"{fields}}}"#)
        } else {
            let (on, off) = if self.colour { (level.colour(), "\x1b[0m") } else { ("", "") };
            let _ = if self.journal { Ok(()) } else { write!(line, "{} ", Stamp(now, false)) };
            writeln!(line, "{on}{:<5}{off} {event:<16} {says}{fields}", level.word().to_uppercase())
        };
        line
    }

    /// The thread that writes.
    fn write_all(&self, take: &Receiver<Line>, mut out: Output) {
        let often = self.minute / 60;
        let mut looked = Instant::now();
        let mut check = Instant::now();
        loop {
            let mut wait =
                if self.held().same.is_empty() && self.lost.load(Relaxed) == 0 { Duration::MAX } else { often };
            if out.has_file() {
                if Instant::now() >= check {
                    out.check(self, SystemTime::now());
                    check = Instant::now() + self.minute;
                }
                wait = wait.min(check.saturating_duration_since(Instant::now()));
            }
            let next = match wait {
                Duration::MAX => take.recv().map_err(|_| RecvTimeoutError::Disconnected),
                wait => take.recv_timeout(wait),
            };
            let end = match next {
                Ok(Line::Text(line)) => {
                    self.waiting.fetch_sub(1, Relaxed);
                    out.put(self, &line);
                    None
                }
                Ok(Line::End(done)) => Some(done),
                Ok(Line::Wake) | Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if end.is_some() || looked.elapsed() >= often {
                looked = Instant::now();
                self.due(end.is_some()).iter().for_each(|line| out.put(self, line));
                // Straight out, and taken off the count only then.
                let lost = self.lost.load(Relaxed);
                if lost > 0 {
                    let lines = i64::try_from(lost).unwrap_or(i64::MAX);
                    let (row, fields) = event::server::lines_lost { lines }.parts();
                    self.held().note(row, row.event, SystemTime::now(), &fields, None);
                    out.put(self, &self.whole(row, &self.all(&fields, self.json)));
                    self.lines[row.level as usize].fetch_add(1, Relaxed);
                    self.lost.fetch_sub(lost, Relaxed);
                }
            }
            if let Some(done) = end {
                let _ = done.send(());
            }
        }
    }

    fn flush(&self, most: Duration) {
        let ((done, wait), until) = (sync_channel(1), Instant::now() + most);
        // It may have to wait for a place too.
        while self.to.try_send(Line::End(done.clone())).is_err() {
            if Instant::now() >= until {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let _ = wait.recv_timeout(until.saturating_duration_since(Instant::now()));
    }
}

impl Event {
    /// Whether it may have one more line in this minute.
    fn has_room(&mut self, now: Instant, minute: Duration) -> bool {
        if self.minute.is_none_or(|began| now.duration_since(began) >= minute) {
            (self.minute, self.lines) = (Some(now), 0);
        }
        self.lines < LINES_A_MINUTE
    }
}

impl Held {
    fn note(&mut self, row: &Row, key: &str, now: SystemTime, fields: &[Field], number: Option<Number>) {
        // Unlike the host's log, these fields go over the web and into bug reports.
        let mut line = String::new();
        for (name, value) in fields {
            if !matches!(value, Value::Local(_) | Value::Ip(_) | Value::Who(Who::Ip(_))) && *name != "said" {
                put(&mut line, false, name, value);
            }
        }
        self.newest += 1;
        let problems = &mut self.events.entry(row.event).or_default().problems;
        if let Some(i) = problems.iter().position(|one| one.key == key)
            && let Some(mut one) = problems.remove(i)
        {
            (one.seq, one.last, one.count, one.fields) = (self.newest, now, one.count + 1, line);
            one.requests.extend(number);
            if one.requests.len() > NUMBERS {
                one.requests.pop_front();
            }
            problems.push_back(one);
            return;
        }
        if problems.len() >= PROBLEMS {
            problems.pop_front();
        }
        let Row { event, says, level, .. } = *row;
        problems.push_back(Problem {
            event,
            says,
            level,
            key: key.into(),
            seq: self.newest,
            first: now,
            last: now,
            count: 1,
            fields: line,
            requests: number.into_iter().collect(),
        });
    }
}

/// Adds a field to a line.
fn put(line: &mut String, json: bool, name: &str, value: &Value) {
    let number = |line: &mut String, name: &str, number: fmt::Arguments| {
        let _ = if json { write!(line, r#","{name}":{number}"#) } else { write!(line, " {name}={number}") };
    };
    match value {
        Value::None => {}
        Value::Number(n) => number(line, name, format_args!("{n}")),
        // JSON has no other.
        Value::Ms(n) => number(line, name, format_args!("{:.1}", if n.is_finite() { *n } else { 0.0 })),
        Value::Word(text) => word(line, json, name, text),
        Value::Text(text) | Value::Local(text) => word(line, json, name, text),
        Value::Ip(ip) => word(line, json, name, &ip.to_string()),
        Value::Who(Who::User(id)) => number(line, "user", format_args!("{id}")),
        Value::Who(Who::Account(id)) => number(line, "account", format_args!("{id}")),
        Value::Who(Who::Token(id)) => number(line, "token", format_args!("{id}")),
        Value::Who(Who::Webhook(id)) => number(line, "webhook", format_args!("{id}")),
        Value::Who(Who::Ip(ip)) => word(line, json, "ip", &ip.to_string()),
    }
}

/// Only the signs of ASCII that one can see, and spaces. All else is written as JSON writes it, in both forms: a colour of a
/// terminal, a sign that turns the direction, or the end of a line.
fn word(line: &mut String, json: bool, name: &str, text: &str) {
    let _ = if json { write!(line, r#","{name}":"#) } else { write!(line, " {name}=") };
    let is_plain = |b: u8| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\' | b'=');
    if !json && !text.is_empty() && text.len() <= LONGEST && text.bytes().all(is_plain) {
        return line.push_str(text);
    }
    line.push('"');
    for (n, c) in text.chars().enumerate() {
        match c {
            _ if n == LONGEST => {
                line.push_str("...");
                break;
            }
            '"' | '\\' => line.extend(['\\', c]),
            ' '..='~' => line.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(line, "\\u{unit:04x}");
                }
            }
        }
    }
    line.push('"');
}

/// `2026-12-27 14:50:46.945Z`, and with a `T` in the middle for a machine.
struct Stamp(SystemTime, bool);

impl Display for Stamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let all = self.0.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let all = i64::try_from(all).unwrap_or_default();
        let ((y, m, d), ms, between) =
            (civil(all.div_euclid(DAY)), all.rem_euclid(DAY), if self.1 { 'T' } else { ' ' });
        let (hours, minutes, seconds) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
        write!(f, "{y:04}-{m:02}-{d:02}{between}{hours:02}:{minutes:02}:{seconds:02}.{:03}Z", ms % 1000)
    }
}

/// What the libraries say, through `tracing`: only that they warn, and where. Never their words, which can be of a person.
struct Libraries;

impl tracing::Subscriber for Libraries {
    fn enabled(&self, about: &tracing::Metadata<'_>) -> bool {
        about.is_event() && *about.level() <= tracing::Level::WARN
    }

    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::WARN)
    }

    fn event(&self, event: &tracing::Event<'_>) {
        let about = event.metadata();
        event::server::library { library: about.target(), line: about.line().map(i64::from) }.log();
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[cfg(test)]
mod tests;
