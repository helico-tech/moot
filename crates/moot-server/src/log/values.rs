//! What may stand in a field. A text that somebody typed is none of these.

use std::fmt::{self, Display};
use std::io;
use std::net::IpAddr;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    error::Error,
    net::SocketAddr,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use moot_api::Number;
#[cfg(not(target_arch = "wasm32"))]
use moot_api::Time;
#[cfg(not(target_arch = "wasm32"))]
use tokio::task::JoinError;

#[cfg(not(target_arch = "wasm32"))]
use super::Stamp;
#[cfg(not(target_arch = "wasm32"))]
use crate::store;

pub enum Value {
    Number(i64),
    Ms(f64),
    /// One that stands in the code.
    Word(&'static str),
    /// One that only this file can make.
    Text(String),
    /// A host, folder or setting. Only for the host’s own log, never a problem sent over the web.
    Local(String),
    Ip(IpAddr),
    Who(Who),
    /// The field is left out.
    None,
}

/// Whose limit it is: one of them, and never a person together with an address.
#[derive(Debug, Clone, Copy)]
pub enum Who {
    User(i64),
    /// Of the server.
    Account(i64),
    Token(i64),
    Webhook(i64),
    Ip(IpAddr),
}

/// moot's own: an address, a folder, a time, a place in the code, and a sentence put together from those.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own(String);

impl Own {
    /// A file built into the web app, never a path from the request.
    pub fn asset(file: &'static str, line: u32, column: u32) -> Self {
        Self(format!("{file}:{line}:{column}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Own {
    /// Where moot listens.
    pub fn address(at: SocketAddr) -> Self {
        Self(at.to_string())
    }

    /// Where people open moot, or the name of the machine in it.
    pub fn site(url: &str) -> Self {
        let is_of_one = |b: &u8| b.is_ascii_alphanumeric() || b".-:/[]".contains(b);
        Self(url.bytes().take(300).filter(is_of_one).map(char::from).collect())
    }

    pub fn time(at: SystemTime) -> Self {
        Self(Stamp(at, false).to_string())
    }

    /// The same, by the clock that tests can move.
    pub fn moment(at: Time) -> Self {
        Self::time(UNIX_EPOCH + Duration::from_millis(u64::try_from(at.0).unwrap_or_default()))
    }

    /// A folder or a file of moot. Below the home folder it begins with `~`, because that folder is the name of a person.
    pub fn folder(path: &Path) -> Self {
        Self::below(path, std::env::home_dir().as_deref())
    }

    fn below(path: &Path, home: Option<&Path>) -> Self {
        // That of a service is its data folder, as in the image, and has nobody's name.
        let of_a_person = |home: &Path| {
            let above = home.parent().and_then(Path::file_name);
            above.is_some_and(|above| above == "Users" || above == "home")
        };
        let rest =
            home.filter(|home| home.parent().is_some()).and_then(|home| Some((home, path.strip_prefix(home).ok()?)));
        Self(match rest {
            Some((home, rest)) if rest.as_os_str().is_empty() && of_a_person(home) => "~".into(),
            Some((_, rest)) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
            _ => path.display().to_string(),
        })
    }

    /// The same as somebody types it in a shell.
    pub fn in_a_shell(path: &Path) -> Self {
        let Self(shown) = Self::folder(path);
        // A shell knows `~` only without quotes.
        let (home, rest) = shown.strip_prefix("~/").map_or(("", shown.as_str()), |rest| ("~/", rest));
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-+@:".contains(&b);
        Self(match rest.bytes().all(is_plain) {
            true => shown,
            false => format!("{home}'{}'", rest.replace('\'', r"'\''")),
        })
    }

    /// A place in the code, without the folders of the machine that built it.
    pub fn place(file: &str, line: u32) -> Self {
        let short = match file.split_once("registry/src/") {
            Some((_, rest)) => rest.split_once('/').map_or(rest, |(_, rest)| rest),
            None if !file.starts_with('/') => file,
            None => file.find("/library/").or_else(|| file.rfind("/src/")).map_or("elsewhere", |at| &file[at + 1..]),
        };
        Self(format!("{short}:{line}"))
    }

    /// The name of a setting, in one of its three forms, or nearly one.
    pub fn name(name: &str) -> Self {
        let is_of_one = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
        Self(name.bytes().filter(is_of_one).take(60).map(char::from).collect())
    }

    /// `3, 8, 12`, and how many more there are.
    pub fn ids(all: &[i64]) -> Self {
        const MOST: usize = 20;
        let shown = all.iter().take(MOST).map(i64::to_string).collect::<Vec<_>>().join(", ");
        Self(match all.len().saturating_sub(MOST) {
            0 => shown,
            more => format!("{shown} and {more} more"),
        })
    }

    /// `MOOT_URL, MOOT_ADDR and MOOT_DATA`
    pub fn list(all: &[Self]) -> Self {
        let all: Vec<_> = all.iter().map(|one| one.0.clone()).collect();
        Self(crate::settings::list(&all))
    }

    /// `--url --max-upload`
    pub fn words(all: &[Self]) -> Self {
        Self(all.iter().map(|one| one.0.as_str()).collect::<Vec<_>>().join(" "))
    }

    /// A sentence of ours, with what is ours in each `{}`.
    pub fn says(sentence: &'static str, parts: &[Self]) -> Self {
        let mut parts = parts.iter();
        let mut made = String::with_capacity(sentence.len() + 80);
        for (n, piece) in sentence.split("{}").enumerate() {
            if n > 0 {
                made.push_str(parts.next().map_or("", |part| &part.0));
            }
            made.push_str(piece);
        }
        Self(made)
    }
}

impl Display for Own {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&'static str> for Own {
    fn from(word: &'static str) -> Self {
        Self(word.into())
    }
}

impl From<usize> for Own {
    fn from(number: usize) -> Self {
        Self(number.to_string())
    }
}

/// A host name out of a header: its letters, and at most 100 of them.
#[derive(Debug, Clone)]
pub struct Host(String);

#[cfg(not(target_arch = "wasm32"))]
impl Host {
    pub fn of(text: &str) -> Self {
        let is_of_one = |b: &u8| b.is_ascii_alphanumeric() || b".-:[]".contains(b);
        Self(text.bytes().take(100).filter(is_of_one).map(char::from).collect())
    }
}

/// Why something failed, in words that cannot be of a person. Never the text of an error: that can have a whole statement of SQL in it,
/// or a part of what somebody sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause(String);

impl Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&'static str> for Cause {
    fn from(word: &'static str) -> Self {
        Self(word.into())
    }
}

impl From<&io::Error> for Cause {
    // Only the system's own words. An error that a library made up can quote anything.
    fn from(e: &io::Error) -> Self {
        Self(match e.raw_os_error() {
            Some(code) => io::Error::from_raw_os_error(code).to_string(),
            None => e.kind().to_string(),
        })
    }
}

/// Of the database: `store/cause.rs` makes it. `Own` has no words of anybody either.
impl From<Own> for Cause {
    fn from(own: Own) -> Self {
        Self(own.0)
    }
}

impl From<&serde_json::Error> for Cause {
    fn from(e: &serde_json::Error) -> Self {
        Self(format!("JSON, line {}, column {}", e.line(), e.column()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<&JoinError> for Cause {
    fn from(e: &JoinError) -> Self {
        if e.is_panic() { "a part of moot broke".into() } else { "it was cut off".into() }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<&reqwest::Error> for Cause {
    /// Never the address, which can have a secret in it.
    fn from(e: &reqwest::Error) -> Self {
        no_answer(e).into()
    }
}

/// Why another machine did not answer: `timeout`, `tls`, `connect` or `other`.
#[cfg(not(target_arch = "wasm32"))]
pub fn no_answer(e: &reqwest::Error) -> &'static str {
    let mut cause: Option<&(dyn Error + 'static)> = Some(e);
    // So says rustls, through hyper, when it cannot trust the other side or does not understand it.
    let mut is_tls = false;
    while let Some(one) = cause {
        // io::Error::source skips the wrapped error itself, which can be another io::Error.
        if let Some(io) = one.downcast_ref::<io::Error>() {
            is_tls |= io.kind() == io::ErrorKind::InvalidData;
            cause = io.get_ref().map(|inner| inner as &dyn Error);
        } else {
            cause = one.source();
        }
    }
    match e {
        e if e.is_timeout() => "timeout",
        _ if is_tls => "tls",
        e if e.is_connect() => "connect",
        _ => "other",
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<&store::Error> for Cause {
    fn from(e: &store::Error) -> Self {
        match e {
            // The sentence can quote what somebody sent.
            store::Error::Api(e) => e.code.word().into(),
            store::Error::Sql(e) => e.into(),
            store::Error::Older => "the data is from an older moot".into(),
            store::Error::Start(_) => "the data folder".into(),
            store::Error::Full(cause) | store::Error::Other(cause) => cause.clone(),
        }
    }
}

impl From<Own> for Value {
    fn from(own: Own) -> Self {
        Self::Local(own.0)
    }
}

impl From<Host> for Value {
    fn from(host: Host) -> Self {
        Self::Local(host.0)
    }
}

impl From<Cause> for Value {
    fn from(cause: Cause) -> Self {
        Self::Text(cause.0)
    }
}

impl From<Who> for Value {
    fn from(who: Who) -> Self {
        Self::Who(who)
    }
}

impl From<IpAddr> for Value {
    fn from(ip: IpAddr) -> Self {
        Self::Ip(ip)
    }
}

impl From<Number> for Value {
    fn from(number: Number) -> Self {
        Self::Text(number.to_string())
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Self::Number(number)
    }
}

impl From<f64> for Value {
    fn from(ms: f64) -> Self {
        Self::Ms(ms)
    }
}

impl From<&'static str> for Value {
    fn from(word: &'static str) -> Self {
        Self::Word(word)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(one: Option<T>) -> Self {
        one.map_or(Self::None, Into::into)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_is_nobodys_business() {
        let below = |path: &str, home: &str| Own::below(Path::new(path), Some(Path::new(home))).0;
        for (path, home, is) in [
            ("/Users/mia/Library/moot", "/Users/mia", "~/Library/moot"),
            ("/Users/mia", "/Users/mia", "~"),
            ("/home/mia/", "/home/mia", "~"),
            ("/Users/miau/moot", "/Users/mia", "/Users/miau/moot"),
            ("/srv/moot", "/Users/mia", "/srv/moot"),
            // As in the image, and in the unit.
            ("/data", "/data", "/data"),
            ("/var/lib/moot", "/var/lib/moot", "/var/lib/moot"),
            ("/data", "/", "/data"),
            ("/data", "", "/data"),
        ] {
            assert_eq!(below(path, home), is, "{path} {home}");
        }
        assert_eq!(Own::below(Path::new("/srv/moot"), None).0, "/srv/moot");
    }

    #[test]
    fn a_place_has_no_folder_of_the_builder() {
        for (file, is) in [
            ("/Users/mia/.cargo/registry/src/index.crates.io-1949/hyper-1.8.1/src/lib.rs", "hyper-1.8.1/src/lib.rs:7"),
            ("crates/moot-server/src/http.rs", "crates/moot-server/src/http.rs:7"),
            ("/rustc/abc/library/core/src/str/mod.rs", "library/core/src/str/mod.rs:7"),
            ("/Users/mia/moot/crates/moot/src/serve.rs", "src/serve.rs:7"),
            ("/Users/mia/moot/build.rs", "elsewhere:7"),
        ] {
            assert_eq!(Own::place(file, 7).0, is);
        }
    }

    #[test]
    fn what_is_put_together() {
        let parts = [Own::name("MOOT_URL= é"), "url".into(), 3.into()];
        assert_eq!(Own::says("{} counts, and not {} in line {}.", &parts).0, "MOOT_URL counts, and not url in line 3.");
        assert_eq!(Own::says("Nothing.", &parts).0, "Nothing.");
        assert_eq!(Own::says("{} and {}", &parts[..1]).0, "MOOT_URL and ");
        assert_eq!(Own::ids(&[3, 8]).0, "3, 8");
        assert!(Own::ids(&[1; 25]).0.ends_with(", 1 and 5 more"));
        assert_eq!(Own::site("https://chat.example.com:8443/\"<b>é").0, "https://chat.example.com:8443/b");
        assert_eq!(Own::in_a_shell(Path::new("/srv/bob's $(files)")).0, r"'/srv/bob'\''s $(files)'");
        assert_eq!(Host::of(&"é<a>.example\n".repeat(100)).0.len(), 63);
    }
}
