//! `moot whoami`: whose tokens this computer keeps, which one commands go to, and what each may do.

use std::io::Write;
use std::process::ExitCode;

use clap::{ArgMatches, Command};
use moot_api::{ErrorCode, Scope};
use moot_server::time;
use serde_json::{Value, json};

use crate::cli::{self, Address, Client, Failure};
use crate::help;
use crate::login::{Logins, is_server, url_of};
use crate::serve::workspace_url;
use crate::show::{self, plain};

pub fn command() -> Command {
    let details = "It also shows what your token may do and until when. Your other logins stand below it.";
    let command = Command::new("whoami").about("Show who you are, and which workspace commands go to");
    help::page(command.arg(cli::as_json()), details, &["moot whoami"], true)
}

pub fn run(args: &ArgMatches) -> ExitCode {
    let as_json = args.get_flag("json");
    match cli::wait_for(all(args)) {
        Ok(logins) => {
            let text = if as_json { show::json(&logins.json()) + "\n" } else { logins.people() };
            let mut out = std::io::stdout();
            let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(as_json),
    }
}

/// One token of this computer, as its own server tells about it.
#[derive(Default)]
struct Login {
    address: String,
    handle: Option<String>,
    name: Option<String>,
    may: Option<String>,
    manage_until: Option<i64>,
    /// Why nothing else is known.
    problem: Option<String>,
}

struct All {
    current: Option<Login>,
    others: Vec<Login>,
}

async fn all(args: &ArgMatches) -> Result<All, Failure> {
    let logins = Logins::load()?;
    let typed = args.get_one::<(String, Option<String>)>("server").map(url_of);
    let current = typed.as_deref().or_else(|| logins.last());
    if logins.is_empty() {
        return Err(match current {
            Some(url) => Failure::here(ErrorCode::Unauthorized, sign_in(url)),
            None => cli::nobody(Scope::Workspace),
        });
    }
    // Asked side by side: one that is away takes its time.
    let others = logins.urls().filter(|url| current.is_none_or(|here| !here.eq_ignore_ascii_case(url)));
    let asked: Vec<_> =
        current.into_iter().chain(others).map(|url| tokio::spawn(ask(url.to_string().into()))).collect();
    let mut answers = Vec::new();
    for one in asked {
        answers.push(one.await.map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))?);
    }
    let mut answers = answers.into_iter();
    let current = current.and_then(|_| answers.next());
    Ok(All { current, others: answers.collect() })
}

fn sign_in(url: &str) -> String {
    let first = if is_server(url) { "Sign in to the server first" } else { "Sign in first" };
    format!("{first}: moot login {url}")
}

/// Asks this one server for its own login, with its own token.
async fn ask(address: Address) -> Login {
    let url = address.url.clone();
    match who(address).await {
        Ok(login) => Login { address: url, ..login },
        Err(failure) => Login { address: url, problem: Some(failure.message().into()), ..Login::default() },
    }
}

async fn who(address: Address) -> Result<Login, Failure> {
    let client = Client::new(address, None)?.signed_in()?;
    if client.token.is_none() {
        return Err(Failure::here(ErrorCode::Unauthorized, sign_in(&client.address.url)));
    }
    let of_server = is_server(&client.address.url);
    let (person, tokens) =
        if of_server { ("account.show", "account.list_tokens") } else { ("client.boot", "token.list") };
    let (person, tokens) = (client.call(person, &json!({})).await?, client.call(tokens, &json!({})).await?);
    let person = if of_server { &person["account"] } else { &person["me"]["user"] };
    let token = tokens["items"].as_array().into_iter().flatten().find(|token| token["current"] == true);
    let text = |value: &Value| value.as_str().map(str::to_string);
    Ok(Login {
        handle: text(&person["handle"]),
        name: text(&person["name"]),
        may: token.and_then(|token| text(&token["may"])),
        manage_until: token.and_then(|token| token["manage_until"].as_i64()),
        ..Login::default()
    })
}

impl Login {
    fn json(&self) -> Value {
        json!({
            "address": self.address, "handle": self.handle, "name": self.name, "may": self.may,
            "manage_until": self.manage_until, "problem": self.problem,
        })
    }

    /// `@sanne, Sanne de Vries, may write`
    fn line(&self) -> String {
        if let Some(problem) = &self.problem {
            return plain(problem);
        }
        let may = self.may.as_ref().map(|may| match self.manage_until {
            Some(at) => format!("may {may} until {}", time::show(at)),
            None => format!("may {may}"),
        });
        let handle = self.handle.as_ref().map(|handle| format!("@{handle}"));
        let all: Vec<_> = [handle, self.name.clone(), may].into_iter().flatten().map(|one| plain(&one)).collect();
        all.join(", ")
    }

    fn url(&self) -> String {
        plain(&self.address)
    }
}

impl All {
    fn json(&self) -> Value {
        json!({
            "current": self.current.as_ref().map(Login::json),
            "others": self.others.iter().map(Login::json).collect::<Vec<_>>(),
        })
    }

    /// Commands of the server use its own login, when there is one beside that of the workspace.
    fn its_server(&self, workspace: &str) -> String {
        let server =
            workspace_url(workspace).ok().filter(|(_, workspace)| workspace.is_some()).map(|(server, _)| server);
        let has_one = |server: &String| self.others.iter().any(|one| one.url().eq_ignore_ascii_case(server));
        server.filter(has_one).map_or_else(String::new, |url| format!("Commands of the server go to {}\n", plain(&url)))
    }

    fn people(&self) -> String {
        let mut text = match &self.current {
            Some(login) => {
                format!("{}\nCommands go to {}\n{}", login.line(), login.url(), self.its_server(&login.address))
            }
            None => "No command goes anywhere by itself. Say where with --server, or sign in again with moot login.\n"
                .into(),
        };
        if !self.others.is_empty() {
            text.push_str("\nYour other logins:\n");
        }
        let wide = self.others.iter().map(|one| one.url().chars().count()).max().unwrap_or(0) + 2;
        for one in &self.others {
            text.push_str(&format!("{:wide$}{}\n", one.url(), one.line()));
        }
        text
    }
}
