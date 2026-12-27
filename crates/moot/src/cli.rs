//! The CLI made from the operation table: `moot server info` calls `server.info` on a server, and `moot user list` calls
//! `user.list` in a workspace.

use std::error::Error;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::{ApiError, ErrorCode, OPS, Op, Scope};
use moot_server::{auth, log};
use reqwest::redirect::Policy;
use serde_json::{Map, Value, json};

use crate::args::{self, kebab};
use crate::login::Logins;
use crate::project::Project;
use crate::serve::{home, workspace_url};
use crate::show::{self, Names, plain};

/// The operations that are commands.
fn all() -> impl Iterator<Item = &'static Op> {
    OPS.iter().filter(|op| op.cli())
}

/// Where a server listens when nobody says something else.
pub const HERE: &str = "http://localhost:8484";

/// What people type all day: an operation under a short name.
struct Short {
    name: &'static str,
    about: &'static str,
    example: &'static str,
    id: &'static str,
    /// What goes without a flag, in order. The other fields have the flags that they have in the operation.
    positional: &'static [&'static str],
}

const SHORT: &[Short] = &[
    Short {
        name: "send",
        about: "Writes a message in a channel, or to somebody: @ben",
        example: "moot send general \"The new rack is in.\"\n         git log -1 | moot send @ben -",
        id: "message.send",
        positional: &["channel", "text"],
    },
    Short {
        name: "log",
        about: "The newest messages of a channel, or one thread. What the server itself says is in moot logs",
        example: "moot log general --limit 20",
        id: "message.list",
        positional: &["channel"],
    },
    Short {
        name: "channels",
        about: "Every public channel, and the private ones and direct messages that you are in",
        example: "moot channels",
        id: "channel.list",
        positional: &[],
    },
    Short {
        name: "find",
        about: "The messages with these words, the newest first",
        example: "moot find summer fair",
        id: "message.search",
        positional: &["query"],
    },
];

fn short(name: &str) -> Option<(&'static Short, &'static Op)> {
    let short = SHORT.iter().find(|short| short.name == name)?;
    Some((short, all().find(|op| op.id == short.id)?))
}

/// Adds a command for each of them, under its noun, and the short ones, and the flag that says which workspace they ask.
pub fn add_operations(root: Command) -> Command {
    let server = Arg::new("server")
        .long("server")
        .global(true)
        .value_name("url")
        .value_parser(workspace_url)
        .display_order(100)
        .help(format!(
            "The workspace that a command asks: https://chat.example.com/harbour-bikes [default: that of the .moot of this \
             folder, then that of the last moot login, or {HERE}]"
        ));
    let mut root = root.arg(server);
    for (short, op) in SHORT.iter().filter_map(|one| short(one.name)) {
        let mut command = command(op, short.name, short.positional)
            .about(short.about)
            .after_help(format!("Example: {}", short.example))
            .display_order(0);
        // Words, and nobody has to put them in quotes.
        if op.id == "message.search" {
            command = command.mut_arg("query", |query| query.num_args(1..));
        }
        root = root.subcommand(command);
    }
    for op in all() {
        let Some((noun, verb)) = op.id.split_once('.') else { continue };
        if root.find_subcommand(noun).is_none() {
            let verbs: Vec<_> = all().filter_map(|op| op.id.strip_prefix(noun)?.strip_prefix('.')).collect();
            let about = kebab(&verbs.join(", "));
            // After those that are made by hand.
            let place = 10 + root.get_subcommands().count();
            let noun = Command::new(noun).about(about).display_order(place);
            root = root.subcommand(noun.subcommand_required(true).arg_required_else_help(true));
        }
        root = root.mut_subcommand(noun, |c| c.subcommand(command(op, &kebab(verb), op.positional)));
    }
    root
}

pub fn as_json(help: &'static str) -> Arg {
    Arg::new("json").long("json").action(ArgAction::SetTrue).help(help)
}

fn command(op: &Op, name: &str, positional: &[&str]) -> Command {
    Command::new(name.to_string())
        .about(op.summary())
        .after_help(format!("Example: {}", op.example()))
        .args(args::from_schema(&op.input_schema(), positional))
        .arg(as_json("One compact line, for programs"))
}

fn find(noun: &str, verb: &str) -> Option<&'static Op> {
    let id = format!("{noun}.{}", verb.replace('-', "_"));
    all().find(|op| op.id == id)
}

/// Runs `moot <noun> <verb>`, or a short one: the answer goes to stdout, what went wrong to stderr.
pub fn run(name: &str, args: &ArgMatches) -> ExitCode {
    let (op, args) = match (short(name), args.subcommand()) {
        (Some((_, op)), _) => (op, args),
        (None, Some((verb, args))) => match find(name, verb) {
            Some(op) => (op, args),
            None => return ExitCode::FAILURE,
        },
        (None, None) => return ExitCode::FAILURE,
    };
    let as_json = args.get_flag("json");
    let done = wait_for(async {
        let client = Client::new(address(op.scope, args)?, None)?.signed_in(op.scope)?;
        let mut input = args::to_input(&op.input_schema(), args);
        // The one field that can be long.
        if input["text"] == "-" {
            input["text"] = stdin()?.into();
        }
        if name == "send"
            && let Some(handle) = input["channel"].as_str().filter(|channel| channel.starts_with('@'))
        {
            input["channel"] = client.call("dm.open", &json!({"users": [handle]})).await?["id"].take();
        }
        let output = match op.id {
            "message.send" => send(&client, input).await?,
            _ => client.call(op.id, &input).await?,
        };
        if as_json {
            return Ok((show::json(&output) + "\n", None));
        }
        let names = match op.id {
            "client.boot" => Names::of(&output),
            // Without them it shows the ids.
            _ if show::has_ids(&output) => {
                client.call("client.boot", &json!({})).await.map(|boot| Names::of(&boot)).unwrap_or_default()
            }
            _ => Names::default(),
        };
        Ok((show::people(op.id, &output, &names), show::more(&output)))
    });
    match done {
        Ok((text, note)) => {
            // Not `print!`, which panics when the reader is gone: `moot user list | head -1`.
            let mut out = std::io::stdout();
            let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            note.into_iter().for_each(log);
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(as_json),
    }
}

/// A workspace, or the server.
pub struct Address {
    /// What people call it, and what its token is kept under.
    pub url: String,
    /// The server of a project: where it really listens. That one is never asked through a proxy.
    here: Option<String>,
}

impl Address {
    /// The server of a project on this machine.
    pub fn here(addr: SocketAddr) -> Self {
        Self { url: home(None, &addr.to_string()), here: Some(format!("http://{addr}")) }
    }

    /// The only workspace of a project. `how`: what somebody types before the address of a workspace, when there are more.
    pub fn in_project(project: &Project, how: &str) -> Result<Self, Failure> {
        let Self { url, here } = Self::here(project.running()?);
        let all = project.workspaces()?;
        match &all[..] {
            [] => {
                let text = "Nobody has set up this moot yet. moot setup-link makes the link.";
                Err(Failure::here(ErrorCode::NotFound, text))
            }
            [one] => Ok(Self { url: format!("{url}/{one}"), here: here.map(|here| format!("{here}/{one}")) }),
            more => {
                let more: Vec<_> = more.iter().map(|one| format!("{how} {url}/{one}")).collect();
                Err(Failure::here(ErrorCode::Invalid, format!("Say which workspace: {}", more.join(", or "))))
            }
        }
    }

    /// Where a program connects to.
    pub fn real(&self) -> &str {
        self.here.as_deref().unwrap_or(&self.url)
    }
}

impl From<String> for Address {
    fn from(url: String) -> Self {
        Self { url, here: None }
    }
}

/// Where an operation goes: contract.md, section 1, "Which server a command means".
pub fn address(scope: Scope, args: &ArgMatches) -> Result<Address, Failure> {
    let typed = args.get_one::<(String, Option<String>)>("server");
    if typed.is_none()
        && let Some(project) = Project::find()?
    {
        return match scope {
            Scope::Server => Ok(Address::here(project.running()?)),
            Scope::Workspace => Address::in_project(&project, "--server"),
        };
    }
    let stored = || Ok::<_, Failure>(Logins::load()?.last().and_then(|url| workspace_url(url).ok()));
    let (server, workspace) = match typed {
        Some(typed) => typed.clone(),
        None => stored()?.unwrap_or((HERE.into(), None)),
    };
    match (scope, workspace) {
        (Scope::Server, _) => Ok(server.into()),
        (Scope::Workspace, Some(workspace)) => Ok(format!("{server}/{workspace}").into()),
        (Scope::Workspace, None) => {
            let text = format!("Say which workspace: --server {server}/<workspace>");
            Err(Failure::here(ErrorCode::Invalid, text))
        }
    }
}

/// All of stdin. More than a message can have is for the server to refuse.
fn stdin() -> Result<String, Failure> {
    let (mut text, most) = (String::new(), 1 << 20);
    let read = std::io::stdin().lock().take(most).read_to_string(&mut text);
    read.map_err(|e| Failure::here(ErrorCode::Invalid, format!("Cannot read the text from stdin: {e}")))?;
    Ok(text)
}

/// Runs to its end what asks a server.
pub fn wait_for<T>(work: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    runtime.map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))?.block_on(work)
}

/// Asks one workspace, or the server.
pub struct Client {
    http: reqwest::Client,
    pub address: Address,
    pub token: Option<String>,
}

impl Client {
    pub fn new(address: Address, token: Option<String>) -> Result<Self, Failure> {
        let http = reqwest::Client::builder();
        let http = if address.here.is_some() { http.no_proxy() } else { http };
        let http = http
            // The shorter one, so that an address where nobody answers is known as one where nothing was sent.
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            // moot never sends one, and it could lead to another server, with the token.
            .redirect(Policy::none())
            .build()
            .map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))?;
        Ok(Self { http, address, token })
    }

    /// With what `moot login` stored for this workspace. To the server a token is nobody, so it gets none.
    pub fn signed_in(self, scope: Scope) -> Result<Self, Failure> {
        let token = match scope {
            Scope::Server => None,
            Scope::Workspace => Logins::load()?.token(&self.address.url).map(str::to_string),
        };
        Ok(Self { token, ..self })
    }

    /// The token was good once.
    pub fn ended(&self) -> String {
        format!("Your token does not work any more. Sign in again: moot login {}", self.address.url)
    }

    pub async fn call(&self, id: &str, input: &Value) -> Result<Value, Failure> {
        let (Self { http, address, token }, url) = (self, &self.address.url);
        let away = |e: reqwest::Error| {
            let unsure = !e.is_connect();
            let mut cause: &dyn Error = &e;
            while let Some(deeper) = cause.source() {
                cause = deeper;
            }
            // The library says "deadline has elapsed" for some of them.
            let cause = if e.is_timeout() { "it did not answer in time".into() } else { cause.to_string() };
            let text = format!("Can’t reach moot at {url}: {cause}. Is it running? --server names another one.");
            Failure { unsure, ..Failure::here(ErrorCode::Unavailable, text) }
        };
        let mut request = http.post(format!("{}/api/v1/{id}", address.real())).json(input);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let answer = request.send().await.map_err(away)?;
        let status = answer.status();
        let body = answer.bytes().await.map_err(away)?;
        if status == 200
            && let Ok(output) = serde_json::from_slice(&body)
        {
            return Ok(output);
        }
        Err(match Failure::from_server(status.as_u16(), &body) {
            Some(failure) => match (failure.code(), token) {
                (Some(ErrorCode::Unauthorized), None) => failure.saying(format!("Sign in first: moot login {url}")),
                (Some(ErrorCode::Unauthorized), Some(_)) => failure.saying(self.ended()),
                _ => failure,
            },
            // Such as the page of a proxy that stands in front of a moot that is down, or that waited too long for it.
            None => {
                let away = status.is_server_error();
                let code = if away { ErrorCode::Unavailable } else { ErrorCode::Internal };
                let text = format!("What answers at {url} is not moot (status {status}). --server names another one.");
                Failure { unsure: away, ..Failure::here(code, text) }
            }
        })
    }
}

/// What a command could not do, and why.
#[derive(Debug)]
pub struct Failure {
    /// As the server sent it, also with a code or a field that this program does not know.
    error: Map<String, Value>,
    /// `None`: it is not from the server.
    status: Option<u16>,
    /// The line broke after the request went out: nobody knows whether the server did it.
    unsure: bool,
    /// Whether the same command again would do it twice, if it was done.
    twice: bool,
}

impl Failure {
    pub fn here(code: ErrorCode, message: impl Into<String>) -> Self {
        let error = match json!(ApiError::new(code, message)) {
            Value::Object(error) => error,
            _ => Map::new(),
        };
        Self { error, status: None, unsure: false, twice: false }
    }

    /// What a server says that is moot. Anything else has no code and no sentence.
    fn from_server(status: u16, body: &[u8]) -> Option<Self> {
        let Value::Object(error) = serde_json::from_slice::<Value>(body).ok()?.get_mut("error")?.take() else {
            return None;
        };
        let is_moot = error.get("code")?.is_string() && error.get("message")?.is_string();
        is_moot.then_some(Self { error, status: Some(status), unsure: false, twice: false })
    }

    /// `None`: a code that this program does not know.
    pub fn code(&self) -> Option<ErrorCode> {
        serde_json::from_value(self.error.get("code")?.clone()).ok()
    }

    pub fn message(&self) -> &str {
        self.error.get("message").and_then(Value::as_str).unwrap_or_default()
    }

    /// Whether the same may work later.
    pub fn is_for_now(&self) -> bool {
        self.exit() == 6
    }

    /// The same, in words for a terminal.
    pub fn saying(mut self, message: String) -> Self {
        self.error.insert("message".into(), message.into());
        self
    }

    /// contract.md, section 1, "Errors".
    fn exit(&self) -> u8 {
        self.code().map_or_else(|| exit_of(self.status.unwrap_or_default()), exit)
    }

    pub fn print(mut self, as_json: bool) -> ExitCode {
        let exit = self.exit();
        if as_json {
            self.error.insert("status".into(), self.status.into());
            self.error.insert("retryable".into(), (self.is_for_now() && !self.twice).into());
            log(show::json(&json!({ "error": self.error })));
        } else {
            log(plain(self.message()));
        }
        ExitCode::from(exit)
    }
}

fn exit(code: ErrorCode) -> u8 {
    match code {
        ErrorCode::Internal => 1,
        ErrorCode::Invalid | ErrorCode::TooLarge | ErrorCode::NoOperation => 2,
        ErrorCode::Unauthorized | ErrorCode::Forbidden => 3,
        ErrorCode::NotFound | ErrorCode::Gone => 4,
        ErrorCode::Conflict => 5,
        ErrorCode::RateLimited | ErrorCode::Unavailable => 6,
        ErrorCode::NeedsPerson => 7,
    }
}

/// The same for a code of a newer server, by the HTTP status.
fn exit_of(status: u16) -> u8 {
    match status {
        400 | 413 => 2,
        401 | 403 => 3,
        404 | 410 => 4,
        409 => 5,
        429 | 500.. => 6,
        _ => 1,
    }
}

/// Sends a message, and once more when the line broke. The nonce makes that one message.
async fn send(client: &Client, mut input: Value) -> Result<Value, Failure> {
    let typed = input["nonce"].is_string();
    if !typed {
        let random = auth::uid().map_err(|e| Failure::here(ErrorCode::Internal, e.message))?;
        input["nonce"] = random.iter().map(|byte| format!("{byte:02x}")).collect::<String>().into();
    }
    match client.call("message.send", &input).await {
        Err(e) if e.unsure => {}
        done => return done,
    }
    let e = match client.call("message.send", &input).await {
        // What it says about this message would have been the answer to the first try too.
        Err(e) if !matches!(e.status, Some(400 | 403 | 404 | 409 | 413)) => e,
        done => return done,
    };
    let how = match input["nonce"].as_str() {
        Some(nonce) if !typed => format!("To try again, add --nonce {nonce} to the same command."),
        _ => "The same command again does not send it twice.".into(),
    };
    let message = format!("{} It may have been sent. {how}", e.message());
    Err(Failure { twice: !typed, ..e.saying(message) })
}

/// What clap found wrong with the command line. Also the way out of `--help` and `--version`.
pub fn usage(e: &clap::Error) -> ExitCode {
    // clap stopped before it knew the flags.
    let as_json = std::env::args_os().take_while(|arg| arg != "--").any(|arg| arg == "--json");
    if !e.use_stderr() || !as_json {
        e.exit();
    }
    let text = e.to_string();
    let what = text.split("\n\n").next().unwrap_or_default().trim_start_matches("error: ");
    let message = what.split_whitespace().collect::<Vec<_>>().join(" ");
    Failure::here(ErrorCode::Invalid, message).print(true)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;

    use super::*;

    /// contract.md, section 1: a code that a newer server has.
    #[test]
    fn an_unknown_code_goes_by_the_status() {
        for (status, exit) in [
            (400, 2),
            (401, 3),
            (403, 3),
            (404, 4),
            (409, 5),
            (410, 4),
            (413, 2),
            (418, 1),
            (429, 6),
            (500, 6),
            (503, 6),
        ] {
            let body = r#"{"error": {"code": "out_of_tea", "message": "No tea."}}"#;
            let failure = Failure::from_server(status, body.as_bytes()).unwrap();
            assert_eq!((failure.code(), failure.message(), failure.exit()), (None, "No tea.", exit), "{status}");
        }
        for other in ["<html/>", "{}", r#"{"error": "no"}"#, r#"{"error": {"code": 1000, "message": "No."}}"#] {
            assert!(Failure::from_server(503, other.as_bytes()).is_none(), "{other}");
        }
    }

    /// The words of an example. Between double quotes a space is text: `moot message send --channel general "hi there"`.
    fn words(example: &'static str) -> Vec<&'static str> {
        let parts = example.split('"').enumerate();
        parts.flat_map(|(i, part)| if i % 2 == 1 { vec![part] } else { part.split_whitespace().collect() }).collect()
    }

    #[test]
    fn every_operation_has_a_cli_command() {
        let mut root = crate::command();
        root.build();
        root.clone().debug_assert();

        let made_by_hand = [
            "serve",
            "init",
            "start",
            "stop",
            "status",
            "logs",
            "login",
            "watch",
            "setup-link",
            "sign-in-link",
            "help",
        ];
        let is_noun = |name: &str| !made_by_hand.contains(&name) && short(name).is_none();
        let nouns = root.get_subcommands().filter(|noun| is_noun(noun.get_name()));
        let commands: BTreeSet<_> = nouns
            .flat_map(|noun| noun.get_subcommands().map(move |verb| (noun.get_name(), verb.get_name())))
            .filter(|(_, verb)| *verb != "help")
            .map(|(noun, verb)| find(noun, verb).unwrap_or_else(|| panic!("{noun} {verb} is no operation")).id)
            .collect();
        assert_eq!(commands, all().map(|op| op.id).collect());
        let of_the_server: Vec<_> = all().filter(|op| op.scope == Scope::Server).map(|op| op.id).collect();
        assert_eq!(of_the_server, ["server.info"]);

        for op in all() {
            let args = root.clone().try_get_matches_from(words(op.example()));
            let args = args.unwrap_or_else(|e| panic!("the example of {} does not work: {e}", op.id));
            let (noun, args) = args.subcommand().unwrap();
            let (verb, _) = args.subcommand().unwrap();
            assert_eq!(find(noun, verb).unwrap().id, op.id, "its example is that of another one");

            let command = root.find_subcommand_mut(noun).and_then(|noun| noun.find_subcommand_mut(verb)).unwrap();
            let help = command.render_help().to_string();
            assert!(help.contains(op.example()) && help.contains(op.summary().trim_end_matches('.')), "{help}");
            for field in op.input_schema().get("properties").and_then(Value::as_object).into_iter().flatten() {
                let has = command.get_arguments().any(|arg| arg.get_id() == field.0);
                assert!(has, "{}: `{}` cannot be typed on a command line, see `shape` in args.rs", op.id, field.0);
            }
        }
    }

    /// The short ones are the same operations, with a flag for every field that has no place.
    #[test]
    fn short_forms() {
        let mut root = crate::command();
        root.build();
        for (name, typed, id) in [
            ("send", "moot send general hi --thread-id 3", "message.send"),
            ("send", "moot send @ben -", "message.send"),
            ("log", "moot log #general --thread-id 3 --limit 5 --json", "message.list"),
            ("channels", "moot channels --include-archived", "channel.list"),
            ("find", "moot find summer fair --channel general --from 3d", "message.search"),
        ] {
            let args = root.clone().try_get_matches_from(typed.split(' ')).unwrap();
            assert_eq!((args.subcommand_name(), short(name).unwrap().1.id), (Some(name), id));
        }
        for wrong in ["moot send", "moot send general two words", "moot log", "moot channels general"] {
            assert!(root.clone().try_get_matches_from(wrong.split(' ')).is_err(), "{wrong}");
        }
    }

    /// An agent types them as they stand there. What is in angle brackets is an id.
    #[test]
    fn every_command_of_the_skill() {
        let skill = include_str!("../../../skills/moot/SKILL.md");
        // A line of somebody else's text can end a heredoc, and what follows it runs.
        assert!(!skill.contains("<<"));
        let mut in_block = false;
        let mut commands = Vec::new();
        for line in skill.lines() {
            match line.starts_with("```") {
                true => in_block = !in_block,
                false if in_block => commands.push(line.split(" #").next().unwrap().split(" < ").next().unwrap()),
                false => commands.extend(line.split('`').skip(1).step_by(2).map(|it| it.split(" < ").next().unwrap())),
            }
        }
        commands.retain(|command| command.starts_with("moot "));
        assert!(commands.len() > 12, "{commands:?}");
        for command in commands {
            let typed = words(command).into_iter().map(|word| if word.starts_with('<') { "1" } else { word });
            if let Err(e) = crate::command().try_get_matches_from(typed) {
                assert_eq!(e.kind(), clap::error::ErrorKind::DisplayHelp, "{command}: {e}");
            }
        }
    }

    /// The table of contract.md, section 1, "Errors".
    #[test]
    fn every_error_has_the_status_and_exit_code_of_the_contract() {
        let contract =
            fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/contract.md")).unwrap();
        let table = contract.split("| Code | HTTP | CLI exit |").nth(1).unwrap();
        let rows: Vec<_> = table.lines().skip(2).take_while(|line| line.starts_with('|')).collect();
        assert_eq!(rows.len(), 12);
        for row in rows {
            let cells: Vec<_> = row.split('|').map(|cell| cell.trim().trim_matches('`')).collect();
            let code: ErrorCode = serde_json::from_value(cells[1].into()).unwrap();
            assert_eq!(
                (code.status().to_string(), exit(code).to_string()),
                (cells[2].into(), cells[3].into()),
                "{row}"
            );
        }
    }
}
