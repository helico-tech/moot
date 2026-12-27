//! `moot login`, and the tokens that it keeps: one for each workspace, in the config folder of the person.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File};
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Arg, ArgMatches, Command};
use moot_api::ErrorCode;
use moot_server::log;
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

pub fn run(args: &ArgMatches) -> ExitCode {
    match login(args) {
        Ok(who) => {
            log(who);
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(false),
    }
}

fn login(args: &ArgMatches) -> Result<String, Failure> {
    let typed = args.get_one::<(String, Option<String>)>("address").or_else(|| args.get_one("server"));
    let nowhere = |server: &str| {
        let text = format!("Say which workspace: moot login {server}/<workspace>");
        Failure::here(ErrorCode::Invalid, text)
    };
    let (address, in_project) = match (typed, Project::find) {
        (Some((server, Some(workspace))), _) => (format!("{server}/{workspace}").into(), false),
        (Some((server, None)), _) => return Err(nowhere(server)),
        (None, project) => match project()? {
            Some(project) => (Address::in_project(&project, "moot login")?, true),
            None => return Err(nowhere(cli::HERE)),
        },
    };
    let url = address.url.clone();
    let mut logins = Logins::load()?;
    log(format_args!(
        "Make an access token at {url}/settings/tokens, and for a bot at {url}/settings/bots. Paste it here."
    ));
    let token = ask().map_err(|e| Failure::here(ErrorCode::Invalid, format!("Cannot read the token: {e}")))?;
    let token = token.trim();
    // What it is made of also makes sure that it can stand in a header.
    let is_one = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if !token.starts_with("moot_") || !token.chars().all(is_one) {
        return Err(Failure::here(ErrorCode::Invalid, "That is no access token. One starts with moot_."));
    }
    let boot = cli::wait_for(async {
        let client = Client::new(address, Some(token.to_string()))?;
        client.call("client.boot", &json!({})).await
    });
    let boot = boot.map_err(|e| match e.code() {
        Some(ErrorCode::Unauthorized) => e.saying(format!(
            "This token does not work at {url}. Look whether that is the address of the workspace where you made it."
        )),
        _ => e,
    })?;
    logins.keep(&url, token, in_project)?;
    let name = |value: &Value| plain(value.as_str().unwrap_or_default());
    let (workspace, handle) = (name(&boot["workspace"]["name"]), name(&boot["me"]["user"]["handle"]));
    let which = if in_project {
        "Commands in this project go there."
    } else {
        "Commands go there when you do not say --server."
    };
    Ok(format!("Signed in to {workspace} as @{handle}. {which}"))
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

/// What `moot login` stored: the token of each workspace, by its address.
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

    /// The token for this workspace, and never that of another one.
    pub fn token(&self, url: &str) -> Option<&str> {
        self.all.get(&url.to_ascii_lowercase()).map(String::as_str)
    }

    pub fn last(&self) -> Option<&str> {
        self.last.as_deref()
    }

    /// Stores it in a file that only its owner can read. One of a project is not where the commands of other folders go.
    fn keep(&mut self, url: &str, token: &str, in_project: bool) -> Result<(), Failure> {
        let url = url.to_ascii_lowercase();
        self.all.insert(url.clone(), token.to_string());
        if !in_project {
            self.last = Some(url);
        }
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
