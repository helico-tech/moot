//! A moot in a project folder: what its `.moot` holds, when moot uses it, and which server a command on this machine means.
//! contract.md, section 1, "In a project folder".

use std::fs::{self, File, Metadata, TryLockError};
use std::io::{self, ErrorKind, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use moot_api::ErrorCode;
use moot_server::settings::{Lines, quoted};
use moot_server::{auth, store};

use crate::cli::Failure;
use crate::config;
use crate::serve::home;

const FOLDER: &str = ".moot";
/// In the data folder: held by the server that runs there, and it says which one that is and where it listens.
pub const LOCK: &str = "moot.lock";

/// A `.moot` that moot can use.
#[derive(Debug, Clone)]
pub struct Project {
    pub folder: PathBuf,
}

impl Project {
    /// The nearest one: in the working folder, or in one above it. A folder that cannot be looked into has none.
    pub fn find() -> Result<Option<Self>, Failure> {
        let Ok(here) = std::env::current_dir() else { return Ok(None) };
        let mut all = here.ancestors().map(|folder| folder.join(FOLDER));
        all.find(|folder| fs::symlink_metadata(folder).is_ok()).map(Self::checked).transpose()
    }

    /// The one that this folder has, or will have.
    pub fn of(folder: &Path) -> PathBuf {
        folder.join(FOLDER)
    }

    /// Whether this folder is that of a project.
    pub fn is_one(folder: &Path) -> bool {
        folder.ends_with(FOLDER)
    }

    /// Looks whether moot can trust it: it may have come with somebody else's files. "What moot trusts" in the contract.
    pub fn checked(folder: PathBuf) -> Result<Self, Failure> {
        let shown = folder.display();
        let about = fs::symlink_metadata(&folder).map_err(|e| cannot_use(&folder, e))?;
        if about.is_symlink() {
            return Err(is_link(&folder));
        }
        if !about.is_dir() {
            return Err(refused(format!("{shown} is not a folder, so moot does not use it.")));
        }
        if !is_ours(&folder, &about)? {
            return Err(refused(format!(
                "{shown} belongs to another user, so moot does not use it. Run moot as the user who made it, without sudo."
            )));
        }
        if about.mode() & 0o077 != 0 {
            let quoted = format!("'{}'", folder.display().to_string().replace('\'', r"'\''"));
            return Err(refused(format!(
                "Others can look into {shown}, so moot does not use it. If you made it: chmod -R go= {quoted}. If it came with \
                 somebody else's files, do not use it: say which server you mean with --server or --data."
            )));
        }
        only_real(&folder)?;
        Ok(Self { folder })
    }

    pub fn data(&self) -> PathBuf {
        self.folder.join("data")
    }

    pub fn config(&self) -> PathBuf {
        self.folder.join("config.toml")
    }

    /// The file of 0.5.0 to 0.7.0, which counts while there is no `config.toml`. moot never changes it.
    fn old_settings(&self) -> PathBuf {
        self.folder.join("settings")
    }

    /// The one that counts, also when neither is there.
    pub fn file(&self) -> PathBuf {
        let (new, old) = (self.config(), self.old_settings());
        let is_there = |file: &Path| fs::symlink_metadata(file).is_ok();
        if !is_there(&new) && is_there(&old) { old } else { new }
    }

    pub fn log(&self) -> PathBuf {
        self.folder.join("moot.log")
    }

    /// Which server has to stop.
    pub fn stop(&self) -> PathBuf {
        self.folder.join("stop")
    }

    /// The file that counts, and what it says. It always has an address, and never the default: that is another moot.
    pub fn settings(&self) -> Result<(PathBuf, Lines), Failure> {
        let file = self.file();
        let shown = file.display().to_string();
        let lines = if file == self.old_settings() {
            let text = fs::read(&file).map_err(|e| cannot_use(&file, e))?;
            let text = String::from_utf8_lossy(&text);
            let addr = parse(&text).map_err(|why| refused(format!("{shown}{why}")))?;
            let line = text.lines().take_while(|line| !line.trim().starts_with("MOOT_ADDR")).count() + 1;
            Lines::from([("addr", (addr.to_string(), line))])
        } else if fs::symlink_metadata(&file).is_ok() {
            config::read(&file, &shown, true)?
        } else {
            return Err(refused(format!("{shown} is missing. moot init writes it.")));
        };
        if lines.contains_key("addr") {
            return Ok((file, lines));
        }
        let old = fs::read(self.old_settings()).ok().and_then(|text| parse(&String::from_utf8_lossy(&text)).ok());
        // Else the links in messages would lead nowhere.
        let what = match old {
            Some(addr) => format!("settings has it: addr = {}", quoted(&addr.to_string())),
            None => "Write where moot listens, like addr = \"127.0.0.1:20417\"".into(),
        };
        Err(refused(format!("{shown}: addr is missing. {what}")))
    }

    /// Where the next server listens.
    pub fn address(&self) -> Result<String, Failure> {
        Ok(self.settings()?.1.remove("addr").map(|(addr, _)| addr).unwrap_or_default())
    }

    /// The server that has the data folder. `None`: nobody.
    pub fn server(&self) -> Result<Option<Held>, Failure> {
        server_in(&self.data())
    }

    /// Where a command of the operation table goes: to the server that runs here, and nowhere else.
    pub fn running(&self) -> Result<SocketAddr, Failure> {
        let away = |text: String| Err(Failure::here(ErrorCode::Unavailable, text));
        match self.server()? {
            None => away("moot does not run here. moot start starts it.".into()),
            Some(Held { addr: None, .. }) => Err(busy()),
            Some(Held { addr: Some(addr), .. }) if !addr.ip().is_loopback() => {
                away(format!("moot listens on {addr} here. Say so: --server {}", home(None, &addr.to_string())))
            }
            Some(Held { addr: Some(addr), .. }) => Ok(addr),
        }
    }

    /// The addresses of the workspaces in it, without those that were deleted. From its database: no server tells that to somebody who is not signed in.
    pub fn workspaces(&self) -> Result<Vec<String>, Failure> {
        let all = self.look(store::workspaces_in)?;
        Ok(all
            .unwrap_or_default()
            .into_iter()
            .filter(|one| one.ready && !one.is_deleted)
            .map(|one| one.address)
            .collect())
    }

    /// Whether somebody has set it up: a server can have people and no workspace.
    pub fn has_people(&self) -> Result<bool, Failure> {
        self.look(store::has_accounts_in)
    }

    fn look<T>(&self, how: impl Fn(&Path) -> store::Result<T>) -> Result<T, Failure> {
        let file = self.data().join("server.db");
        how(&file).map_err(|e| Failure::here(ErrorCode::Internal, format!("Cannot use {}: {e}", file.display())))
    }
}

/// What a server writes in the lock that it holds.
pub struct Held {
    /// New at each start. `None`: it has only just got the lock.
    pub run: Option<String>,
    /// `None`: it does not listen yet, or not any more.
    pub addr: Option<SocketAddr>,
}

fn busy() -> Failure {
    Failure::here(ErrorCode::Unavailable, "moot is starting or stopping here. Try again.")
}

/// The server that holds this data folder. `None`: nobody.
pub fn server_in(data: &Path) -> Result<Option<Held>, Failure> {
    let file = data.join(LOCK);
    let failed = |e| cannot_use(&file, e);
    let mut lock = match File::open(&file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        lock => lock.map_err(failed)?,
    };
    // A shared one, and let go of at once: a server that starts meanwhile tries again.
    match lock.try_lock_shared() {
        Ok(()) => return Ok(None),
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(e)) => return Err(failed(e)),
    }
    let mut text = Vec::new();
    lock.read_to_end(&mut text).map_err(failed)?;
    let text = String::from_utf8_lossy(&text);
    let mut lines = whole_lines(&text);
    let run = lines.next().filter(|run| !run.is_empty()).map(str::to_string);
    Ok(Some(Held { run, addr: lines.next().and_then(|addr| addr.parse().ok()) }))
}

/// Which server a command on this machine means: `config::find` says it.
pub struct Where {
    pub data: PathBuf,
    /// Where a server that starts now listens.
    pub addr: String,
    pub addr_is_typed: bool,
    pub url: Option<String>,
    /// `Some`: nobody named another one, and this one is the nearest.
    pub project: Option<Project>,
}

impl Where {
    pub fn project(project: Project) -> Result<Self, Failure> {
        Ok(Self {
            data: project.data(),
            addr: project.address()?,
            addr_is_typed: false,
            url: None,
            project: Some(project),
        })
    }

    /// Where people on this machine open it, as far as a command knows. In a project that is where the server really listens.
    pub fn home(&self) -> Result<String, Failure> {
        if let (None, false, Some(project)) = (&self.url, self.addr_is_typed, &self.project)
            && let Some(held) = project.server()?
        {
            return Ok(home(None, &held.addr.ok_or_else(busy)?.to_string()));
        }
        Ok(home(self.url.as_deref(), &self.addr))
    }
}

/// Whether some program answers at this port of `localhost`, which is two addresses. To bind it is no test: on macOS that works
/// beside a program that listens on all addresses, and takes its visitors away.
pub fn is_taken(port: u16) -> bool {
    [IpAddr::from(Ipv4Addr::LOCALHOST), Ipv6Addr::LOCALHOST.into()].into_iter().any(|ip| {
        match TcpStream::connect_timeout(&(ip, port).into(), Duration::from_secs(1)) {
            Ok(_) => true,
            Err(e) => e.kind() == ErrorKind::TimedOut,
        }
    })
}

/// The first line of a small file. `None`: it is not written to its end.
pub fn first_line(file: &Path) -> io::Result<Option<String>> {
    let text = fs::read(file)?;
    Ok(whole_lines(&String::from_utf8_lossy(&text)).next().map(str::to_string))
}

/// One without its line end may still be on its way.
fn whole_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n').filter_map(|line| line.strip_suffix('\n'))
}

/// The address in the text of `settings`. What is wrong starts with where it is.
fn parse(text: &str) -> Result<SocketAddr, String> {
    let mut found = None;
    for (i, line) in text.lines().enumerate().map(|(i, line)| (i + 1, line.trim())) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let wrong = |why: &str| Err(format!(", line {i}: {why}"));
        let Some(("MOOT_ADDR", value)) = line.split_once('=') else {
            return wrong("moot does not know this. The only setting is MOOT_ADDR, as in MOOT_ADDR=127.0.0.1:20417.");
        };
        let addr = value.parse::<SocketAddr>().ok().filter(|addr| addr.ip().is_loopback() && addr.port() != 0);
        let Some(addr) = addr else {
            return wrong("the address must be on this machine and have a port, as in MOOT_ADDR=127.0.0.1:20417.");
        };
        if found.replace(addr).is_some() {
            return wrong("MOOT_ADDR is there twice.");
        }
    }
    found.ok_or_else(|| " has no MOOT_ADDR. Remove it, and moot init writes a new one.".into())
}

/// Whether the folder is of the user who runs moot: a file that is made in it for a moment says who that is.
fn is_ours(folder: &Path, about: &Metadata) -> Result<bool, Failure> {
    let secret = auth::secret().map_err(|e| Failure::here(ErrorCode::Internal, e.message))?;
    let mine = folder.join(format!(".whose-{secret}"));
    match File::options().write(true).create_new(true).mode(0o600).open(&mine) {
        Ok(file) => {
            let me = file.metadata().map(|mine| mine.uid());
            let _ = fs::remove_file(&mine);
            Ok(me.map_err(|e| cannot_use(folder, e))? == about.uid())
        }
        // Its owner could have made one.
        Err(e) if e.kind() == ErrorKind::PermissionDenied && about.mode() & 0o300 == 0o300 => Ok(false),
        Err(e) => Err(cannot_use(folder, e)),
    }
}

/// Refuses a link anywhere in it, which could lead to files of somebody else or to another moot, and what is no file at all: moot
/// would wait for ever for what a pipe says.
// shortcut: each command looks at every name in there, 25 ms for 20 000 uploads, upgrade when a project has far more of them
fn only_real(folder: &Path) -> Result<(), Failure> {
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let failed = |e| cannot_use(&folder, e);
        let all = match fs::read_dir(&folder) {
            // The server that runs there has just removed it.
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            all => all.map_err(failed)?,
        };
        for entry in all {
            let entry = entry.map_err(failed)?;
            let kind = match entry.file_type() {
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                kind => kind.map_err(failed)?,
            };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_symlink() {
                return Err(is_link(&entry.path()));
            } else if !kind.is_file() {
                let path = entry.path();
                let text = format!("{} is no file and no folder, so moot does not use this .moot.", path.display());
                return Err(refused(text));
            }
        }
    }
    Ok(())
}

fn is_link(path: &Path) -> Failure {
    refused(format!("{} is a symbolic link, so moot does not use this .moot.", path.display()))
}

fn refused(text: String) -> Failure {
    Failure::here(ErrorCode::Invalid, text)
}

pub fn cannot_use(path: &Path, e: io::Error) -> Failure {
    Failure::here(ErrorCode::Internal, format!("Cannot use {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings() {
        let good = "# made by moot init\n\n  MOOT_ADDR=127.0.0.1:20417\r\n#MOOT_URL=x\n";
        assert_eq!(parse(good), Ok("127.0.0.1:20417".parse().unwrap()));
        assert_eq!(parse("MOOT_ADDR=[::1]:20417"), Ok("[::1]:20417".parse().unwrap()));

        let (unknown, address) = ("moot does not know this. ", "the address must be on this machine and have a port, ");
        for (text, line, why) in [
            ("MOOT_URL=https://chat.example.com", 1, unknown),
            ("# one\nMOOT_ADDR=127.0.0.1:20417\n\nMOOT_DATA=/tmp", 4, unknown),
            ("MOOT_ADDR", 1, unknown),
            ("MOOT_ADDR = 127.0.0.1:20417", 1, unknown),
            ("export MOOT_ADDR=127.0.0.1:20417", 1, unknown),
            ("\nmoot_addr=127.0.0.1:20417", 2, unknown),
            ("\u{fffd}", 1, unknown),
            ("\n\nMOOT_ADDR=", 3, address),
            ("MOOT_ADDR=127.0.0.1", 1, address),
            ("MOOT_ADDR=127.0.0.1:0", 1, address),
            ("MOOT_ADDR=127.0.0.1:99999", 1, address),
            ("MOOT_ADDR=\"127.0.0.1:20417\"", 1, address),
            ("MOOT_ADDR=localhost:20417", 1, address),
            ("MOOT_ADDR=0.0.0.0:20417", 1, address),
            ("MOOT_ADDR=[::]:20417", 1, address),
            ("MOOT_ADDR=203.0.113.9:80", 1, address),
            ("MOOT_ADDR=[::ffff:203.0.113.9]:80", 1, address),
            ("MOOT_ADDR=chat.example.com:80", 1, address),
            ("MOOT_ADDR=127.0.0.1:20417\nMOOT_ADDR=127.0.0.1:20418", 2, "MOOT_ADDR is there twice."),
        ] {
            let e = parse(text).unwrap_err();
            assert!(e.starts_with(&format!(", line {line}: {why}")), "{text:?}: {e}");
        }
        for nothing in ["", "\n", "# MOOT_ADDR=127.0.0.1:20417\n"] {
            assert_eq!(parse(nothing).unwrap_err(), " has no MOOT_ADDR. Remove it, and moot init writes a new one.");
        }
    }

    /// `/var` is of root everywhere, and no test runs as root.
    #[test]
    fn a_folder_of_another_user_is_not_ours() {
        let var = Path::new("/var");
        assert!(!is_ours(var, &fs::metadata(var).unwrap()).unwrap());
        let mine = tempfile::tempdir().unwrap();
        assert!(is_ours(mine.path(), &fs::metadata(mine.path()).unwrap()).unwrap());
        assert_eq!(fs::read_dir(mine.path()).unwrap().count(), 0, "it left something");
    }
}
