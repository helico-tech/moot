//! The same row, level filter and field encoding on both hosts.

use std::fmt::{self, Display, Write as _};
use std::time::{SystemTime, UNIX_EPOCH};

use moot_api::AskedHow;

use super::{PARTS, Value, Who};
use crate::time::{DAY, civil};

/// How many keys moot holds. What does not fit counts as `others`.
pub(crate) const KEYS: usize = 1000;
/// How many lines one event may write in a minute, whatever its keys are.
pub(crate) const LINES_A_MINUTE: u32 = 60;
/// How many different problems of one event are kept.
pub(crate) const PROBLEMS: usize = 50;
/// The numbers of how many requests each of them has.
pub(crate) const NUMBERS: usize = 20;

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
    pub(super) const ALL: [Self; 4] = [Self::Error, Self::Warn, Self::Info, Self::Debug];

    pub fn word(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    /// As the journal of systemd counts them.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn number(self) -> u8 {
        match self {
            Self::Error => 3,
            Self::Warn => 4,
            Self::Info => 6,
            Self::Debug => 7,
        }
    }

    /// The colour in a terminal.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn colour(self) -> &'static str {
        match self {
            Self::Error => "\x1b[31m",
            Self::Warn => "\x1b[33m",
            Self::Info | Self::Debug => "\x1b[2m",
        }
    }
}

/// The setting `log`: how much each part says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Levels(pub(super) [Level; PARTS.len()]);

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

    pub(super) fn allows(self, row: &Row) -> bool {
        // On a full disk this line can be the only record of the change.
        row.event == "server.log_changed" || row.level <= self.0[row.part]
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
    pub(super) part: usize,
    pub event: &'static str,
    /// The sentence. Always the same, so it can be searched for.
    pub says: &'static str,
    pub level: Level,
    /// The fields that make it the same again. `None`: nothing holds it back but the 60 lines a minute.
    pub(super) per: Option<&'static [&'static str]>,
    /// Whether each has its line, though it has a key. Somebody may quote the number of one.
    pub(crate) each: bool,
    /// Whether not even the 60 lines a minute hold it back. Only for what nobody can do without a key: else a stranger fills the log.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) all: bool,
}

pub(super) type Field = (&'static str, Value);

/// These say where something happened. A line that counts has one only when all that it counts happened there.
const WHERE: [&str; 11] =
    ["op", "workspace", "webhook", "user", "account", "token", "file", "seq", "ip", "page", "answer_request"];

impl Row {
    /// A line without `per` shares the volume budget, not a repeat key.
    pub(crate) fn holds(&self) -> bool {
        self.per.is_some() && !self.each
    }

    pub(super) fn key(&self, fields: &[Field]) -> String {
        let mut key = self.event.to_string();
        for by in self.per.unwrap_or_default() {
            // Between two of them something that no value has.
            key.push('\n');
            if let Some((_, value)) = fields.iter().find(|(name, _)| name == by) {
                put(&mut key, false, "", value);
            }
        }
        key
    }

    /// The fields that are true of all that a line counts.
    pub(super) fn shared(&self, fields: &[Field], json: bool) -> String {
        let per = self.per.unwrap_or_default();
        let mut line = String::with_capacity(120);
        for (name, value) in fields {
            if *name != "user" && (per.contains(name) || !WHERE.contains(name)) {
                put(&mut line, json, name, value);
            }
        }
        line
    }
}

/// Unlike the host's log, these fields go over the web and into bug reports.
pub(super) fn problem(fields: &[Field]) -> String {
    let mut line = String::new();
    for (name, value) in fields {
        if !matches!(value, Value::Local(_) | Value::Ip(_) | Value::Who(Who::Ip(_))) && *name != "said" {
            put(&mut line, false, name, value);
        }
    }
    line
}

/// The word for how somebody asked.
pub fn via(how: AskedHow) -> &'static str {
    match how {
        AskedHow::Cli => "cli",
        AskedHow::Mcp => "mcp",
        AskedHow::Http => "api",
        AskedHow::Web => "web",
    }
}

/// The longest text in a field, in characters.
pub(super) const LONGEST: usize = 2000;

pub(super) fn json(line: &mut String, now: SystemTime, row: &Row, fields: &str) -> fmt::Result {
    let (time, level, event, says) = (Stamp(now, true), row.level.word(), row.event, row.says);
    writeln!(line, r#"{{"time":"{time}","level":"{level}","event":"{event}","message":"{says}"{fields}}}"#)
}

pub(super) fn counted(fields: &mut String, json: bool, name: &str, count: u64, since: SystemTime) {
    let count = Value::Number(i64::try_from(count).unwrap_or(i64::MAX));
    put(fields, json, name, &count);
    word(fields, json, "since", &Stamp(since, json).to_string());
}

/// Adds a field to a line.
pub(super) fn put(line: &mut String, json: bool, name: &str, value: &Value) {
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
pub(super) fn word(line: &mut String, json: bool, name: &str, text: &str) {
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
pub(super) struct Stamp(pub SystemTime, pub bool);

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
