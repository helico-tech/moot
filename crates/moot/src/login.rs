//! `moot login` and `moot logout`, and the tokens that they keep: one for each workspace and one for each server, in the config folder
//! of the person.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File};
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Arg, ArgMatches, Command};
use moot_api::ErrorCode;
use moot_server::auth;
use moot_server::log::tell;
use serde_json::{Value, json};

use crate::cli::{self, Address, Client, Failure};
use crate::help;
use crate::project::Project;
use crate::serve::workspace_url;
use crate::show::plain;

pub fn command() -> Command {
    let address = Arg::new("address").value_name("url").value_parser(workspace_url).help(
        "A workspace, or a server. In a project folder with one workspace you can leave it out: then it is that one",
    );
    let details = "It asks for an access token, which you create in the browser. For a workspace that is in Settings, Access \
                   tokens. For a server it is /account/tokens at its address. From then on commands go to the workspace of \
                   your last login.";
    let examples = [
        "moot login https://chat.example.com/harbour-bikes",
        "moot login https://chat.example.com",
        "moot login https://chat.example.com/harbour-bikes < file-with-the-token",
    ];
    help::page(
        Command::new("login").about("Sign in to a workspace, or to a server").arg(address),
        details,
        &examples,
        false,
    )
}

pub fn logout_command() -> Command {
    let address = Arg::new("address")
        .value_name("url")
        .value_parser(workspace_url)
        .help("The workspace or the server [default: that of your last login]");
    let details =
        "It ends at the server, and moot forgets it here. When the server does not answer, revoke it in the browser.";
    let command = Command::new("logout").about("Sign out, and end the token of this computer").arg(address);
    help::page(command, details, &["moot logout"], false)
}

/// Does one of the two, and says what came of it.
pub fn run(args: &ArgMatches, work: fn(&ArgMatches) -> Result<String, Failure>) -> ExitCode {
    match work(args) {
        Ok(done) => {
            tell(done);
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(false),
    }
}

/// A workspace or a server, that somebody typed as the argument, or with `--server` as everywhere.
type Typed = (String, Option<String>);

fn typed(args: &ArgMatches) -> Option<&Typed> {
    args.get_one::<Typed>("address").or_else(|| args.get_one("server"))
}

/// How it is written, and what its login is kept under.
pub fn url_of((server, workspace): &Typed) -> String {
    workspace.as_ref().map_or_else(|| server.clone(), |workspace| format!("{server}/{workspace}"))
}

/// Whether a login is of a server, and not of a workspace.
pub fn is_server(url: &str) -> bool {
    matches!(workspace_url(url), Ok((_, None)))
}

/// Where somebody makes and revokes such a token in the browser.
fn page(url: &str) -> String {
    format!("{url}/{}", if is_server(url) { "account/tokens" } else { "settings/tokens" })
}

/// What a token looks like says which of the two it is for, so the wrong place never gets it.
fn right_kind(token: &str, url: &str) -> Result<(), Failure> {
    // What it is made of also makes sure that it can stand in a header.
    let is_one = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let of_server = token.starts_with(auth::SERVER_TOKEN);
    let text = match workspace_url(url) {
        _ if !token.starts_with("moot_") || !token.chars().all(is_one) => {
            "That is no access token. One starts with moot_.".into()
        }
        Ok((server, None)) if !of_server => {
            format!("This is a token of a workspace. Say which: moot login {server}/<workspace>")
        }
        Ok((server, Some(_))) if of_server => {
            format!("This is a token of the server. Sign in to that: moot login {server}")
        }
        _ => return Ok(()),
    };
    Err(Failure::here(ErrorCode::Invalid, text))
}

pub fn login(args: &ArgMatches) -> Result<String, Failure> {
    let (address, in_project) = match (typed(args), Project::find) {
        (Some(typed), project) => {
            // The server of this project: its commands find it without being the last login.
            let here = || Some(Address::here(project().ok()??.running().ok()?).url);
            (Address::from(url_of(typed)), typed.1.is_none() && here().as_ref() == Some(&typed.0))
        }
        (None, project) => match project()? {
            Some(project) => (Address::in_project(&project, "moot login")?, true),
            None => {
                let text = format!("Say which workspace: moot login {}/<workspace>", cli::HERE);
                return Err(Failure::here(ErrorCode::Invalid, text));
            }
        },
    };
    let url = address.url.clone();
    let of_server = is_server(&url);
    let mut logins = Logins::load()?;
    let for_bots = if of_server { String::new() } else { format!(", and for a bot at {url}/settings/bots") };
    tell(format_args!("Make an access token at {}{for_bots}. Paste it here.", page(&url)));
    let token = ask().map_err(|e| Failure::here(ErrorCode::Invalid, format!("Cannot read the token: {e}")))?;
    let token = token.trim();
    right_kind(token, &url)?;
    let who = cli::wait_for(async {
        let client = Client::new(address, Some(token.to_string()))?;
        client.call(if of_server { "account.show" } else { "client.boot" }, &json!({})).await
    });
    let who = who.map_err(|e| match e.code() {
        Some(ErrorCode::Unauthorized) => e.saying(format!(
            "This token does not work at {url}. Look whether that is the address of the {} where you made it.",
            if of_server { "server" } else { "workspace" }
        )),
        _ => e,
    })?;
    // `moot send` goes on going where it went.
    let is_last =
        !in_project && (!of_server || logins.last.as_ref().is_none_or(|last| *last == url.to_ascii_lowercase()));
    logins.all.insert(url.to_ascii_lowercase(), token.to_string());
    if is_last {
        logins.last = Some(url.to_ascii_lowercase());
    }
    logins.keep()?;
    let name = |value: &Value| plain(value.as_str().unwrap_or_default());
    let (place, handle) = match of_server {
        true => (format!("the server {url}"), name(&who["account"]["handle"])),
        false => (name(&who["workspace"]["name"]), name(&who["me"]["user"]["handle"])),
    };
    let same_server = logins.last().and_then(|last| workspace_url(last).ok()).is_some_and(|(last, _)| last == url);
    let which = match (in_project, of_server) {
        (true, false) => "Commands in this project go there.".to_string(),
        (true, true) => "Commands of the server in this project go there.".into(),
        (false, true) if !is_last && same_server => {
            "Commands of the server go there when you do not say --server.".into()
        }
        (false, true) if !is_last => format!("To ask it, add --server {url} to a command."),
        (false, _) => "Commands go there when you do not say --server.".into(),
    };
    Ok(format!("Signed in to {place} as @{handle}. {which}"))
}

pub fn logout(args: &ArgMatches) -> Result<String, Failure> {
    let mut logins = Logins::load()?;
    let address = match (typed(args), Project::find) {
        (Some(typed), _) => url_of(typed).into(),
        (None, project) => match (project()?, logins.last()) {
            (Some(project), _) => match Address::in_project(&project, "moot logout") {
                // It has no workspace, and only its server is left.
                Err(e) if e.code() == Some(ErrorCode::NotFound) => {
                    let server = Address::here(project.running()?);
                    if logins.token(&server.url).is_none() {
                        return Err(e);
                    }
                    server
                }
                workspace => workspace?,
            },
            (None, Some(last)) => last.to_string().into(),
            (None, None) => {
                let all: Vec<_> = logins.all.keys().map(|url| format!("moot logout {url}")).collect();
                let none = || Failure::here(ErrorCode::Unauthorized, "You are not signed in anywhere.");
                let which = |all: String| Failure::here(ErrorCode::Invalid, format!("Say where: {all}"));
                return Err(if all.is_empty() { none() } else { which(all.join(", or ")) });
            }
        },
    };
    let url = address.url.clone();
    let Some(token) = logins.token(&url).map(str::to_string) else {
        return Err(Failure::here(ErrorCode::Unauthorized, format!("You are not signed in to {url}.")));
    };
    let ended = cli::wait_for(async {
        let client = Client::new(address, Some(token))?;
        match is_server(&url) {
            true => client.call("auth.logout", &json!({})).await,
            false => client.call("token.revoke", &json!({"sure": true})).await,
        }
    });
    logins.all.remove(&url.to_ascii_lowercase());
    let was_last = logins.last.take_if(|last| last.eq_ignore_ascii_case(&url)).is_some();
    logins.keep()?;
    Ok(match ended {
        // One that does not work any more has ended before.
        Err(e) if e.code() != Some(ErrorCode::Unauthorized) => {
            format!("moot forgot it here. It could not end it there: revoke it at {}", page(&url))
        }
        _ if was_last && !logins.all.is_empty() => {
            format!("Signed out of {url}. Your other logins are still there: say which with --server.")
        }
        _ => format!("Signed out of {url}."),
    })
}

/// From the terminal it is asked for without showing it. Else it is the first line of stdin.
fn ask() -> io::Result<String> {
    if io::stdin().is_terminal() {
        return rpassword::prompt_password("Token: ");
    }
    let mut line = String::new();
    io::stdin().lock().take(1000).read_line(&mut line)?;
    Ok(line)
}

/// What `moot login` stored: the token of each workspace and of each server, by its address.
#[derive(Default)]
pub struct Logins {
    all: BTreeMap<String, String>,
    /// The one of the last login: where commands go that do not say where.
    last: Option<String>,
}

impl Logins {
    /// None when nobody has signed in.
    pub fn load() -> Result<Self, Failure> {
        let Some(file) = file() else { return Ok(Self::default()) };
        let wrong = |e: &dyn std::fmt::Display| {
            let text =
                format!("Cannot read {}: {e}. Without that file you can sign in again: moot login", file.display());
            Failure::here(ErrorCode::Internal, text)
        };
        let bytes = match fs::read(&file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            bytes => bytes.map_err(|e| wrong(&e))?,
        };
        let kept: Value = serde_json::from_slice(&bytes).map_err(|e| wrong(&e))?;
        let all = kept["logins"].as_object().ok_or_else(|| wrong(&"it has no logins"))?;
        let all = all.iter().filter_map(|(url, token)| Some((url.clone(), token.as_str()?.to_string())));
        Ok(Self { all: all.collect(), last: kept["last"].as_str().map(str::to_string) })
    }

    /// The token for exactly this address, and never that of another one.
    pub fn token(&self, url: &str) -> Option<&str> {
        self.all.get(&url.to_ascii_lowercase()).map(String::as_str)
    }

    pub fn last(&self) -> Option<&str> {
        self.last.as_deref()
    }

    /// The address of each.
    pub fn urls(&self) -> impl Iterator<Item = &str> {
        self.all.keys().map(String::as_str)
    }

    /// Stores them in a file that only its owner can read.
    fn keep(&self) -> Result<(), Failure> {
        let none = || Failure::here(ErrorCode::Internal, "There is no home folder to keep the token in.");
        let file = file().ok_or_else(none)?;
        let kept = format!("{:#}\n", json!({"last": self.last, "logins": self.all}));
        let write = || {
            let (folder, new) = (file.parent().unwrap_or(&file), file.with_extension("new"));
            DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
            // What a login left that broke off: it may have been open to others.
            match fs::remove_file(&new) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let mut to = File::options().create_new(true).write(true).mode(0o600).open(&new)?;
            to.write_all(kept.as_bytes())?;
            to.sync_all()?;
            fs::rename(&new, &file)
        };
        write().map_err(|e| Failure::here(ErrorCode::Internal, format!("Cannot write {}: {e}", file.display())))
    }
}

/// `~/.config/moot/logins.json`, on macOS too.
fn file() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    Some(set.or_else(|| Some(std::env::home_dir()?.join(".config")))?.join("moot/logins.json"))
}
