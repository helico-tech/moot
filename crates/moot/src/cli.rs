//! The CLI made from the operation table: `moot server info` calls `server.info` on a server, and `moot user list` calls
//! `user.list` in a workspace.

use std::error::Error;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::process::ExitCode;
use std::time::Duration;

use clap::error::ErrorKind;
use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::{ApiError, ErrorBody, ErrorCode, NOUNS, OPS, Op, Scope, Who};
use moot_server::log;
use reqwest::redirect::Policy;
use serde_json::{Value, json};

use crate::args::{self, kebab};
use crate::help;
use crate::login::Logins;
use crate::project::Project;
use crate::serve::{home, workspace_url};
use crate::show::{self, Names, plain};

/// Where a server listens when nobody says something else.
pub const HERE: &str = "http://localhost:8484";

/// What people type all day: an operation under a short name, with its texts and its arguments.
const SHORT: [(&str, &str, &[&str]); 4] = [
    ("read", "message.list", &["moot read website --limit 20", "moot read website --thread 4210"]),
    ("search", "message.search", &["moot search bike rack", "moot search invoice --author tom --from 7d"]),
    ("send", "message.send", &["moot send website \"The new rack is in.\"", "git log -1 | moot send @tom -"]),
    ("channels", "channel.list", &["moot channels"]),
];

fn op(id: &str) -> Option<&'static Op> {
    OPS.iter().find(|op| op.id == id)
}

/// Adds a command for each operation, under its noun, and the short forms, and the flag that says where they ask.
pub fn add_operations(root: Command) -> Command {
    let server =
        Arg::new("server").long("server").global(true).value_name("url").value_parser(workspace_url).hide(true);
    let mut root = root.arg(server);
    for (name, id, examples) in SHORT {
        let Some(op) = op(id) else { continue };
        let details = format!("{} Short for {}.", args::details(op), long(op));
        root = root.subcommand(command(op, name, details.trim(), examples));
    }
    for noun in NOUNS {
        let page = Command::new(noun.name).about(noun.text).subcommand_required(true).arg_required_else_help(true);
        let verbs = OPS
            .iter()
            .filter(|op| op.parts().0 == noun.name)
            .map(|op| command(op, &kebab(op.parts().1), &args::details(op), &op.examples().collect::<Vec<_>>()));
        root = root.subcommand(page.disable_help_subcommand(true).subcommands(verbs));
    }
    root
}

pub fn as_json() -> Arg {
    Arg::new("json").long("json").action(ArgAction::SetTrue).hide(true)
}

/// `moot message send`
fn long(op: &Op) -> String {
    let (noun, verb) = op.parts();
    format!("moot {noun} {}", kebab(verb))
}

fn command(op: &Op, name: &str, details: &str, examples: &[&str]) -> Command {
    let command = Command::new(name.to_string()).about(op.summary());
    let command = command.args(args::from_schema(&op.input_schema(), op.positional)).arg(as_json());
    help::page(command, details, examples, true)
}

/// Which operation `moot <noun> <verb>`, or a short form, runs.
fn meant<'a>(name: &str, args: &'a ArgMatches) -> Option<(&'static Op, &'a ArgMatches)> {
    match (SHORT.iter().find(|(short, ..)| *short == name), args.subcommand()) {
        (Some((_, id, _)), _) => Some((op(id)?, args)),
        (None, Some((verb, args))) => Some((op(&format!("{name}.{}", verb.replace('-', "_")))?, args)),
        (None, None) => None,
    }
}

/// Runs it: the answer goes to stdout, what went wrong to stderr.
pub fn run(name: &str, args: &ArgMatches) -> ExitCode {
    let Some((op, args)) = meant(name, args) else { return ExitCode::FAILURE };
    let as_json = args.get_flag("json");
    let done = wait_for(async {
        let mut input = args::to_input(&op.input_schema(), op.positional, args);
        let client = client(op, &input, args)?;
        // The one field that can be long.
        if input["text"] == "-" {
            input["text"] = stdin()?.into();
        }
        let output = client.call(op.id, &input).await?;
        if as_json {
            return Ok((show::json(&output) + "\n", None));
        }
        let names = match op.id {
            "client.boot" => Names::of(&output),
            // Without them it shows the ids.
            _ if op.scope == Scope::Workspace && show::has_ids(&output) => {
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

/// Whoever asks this operation, with what they are signed in with there.
fn client(op: &Op, input: &Value, args: &ArgMatches) -> Result<Client, Failure> {
    let address = match (op.scope, op.parts().0, input["url"].as_str()) {
        (Scope::Server, "invite", Some(link)) => behind(link, args)?,
        _ => address(op.scope, op.who, args)?,
    };
    let client = Client::new(address, None)?.signed_in()?;
    // Else the input goes to a server that refuses it. The server takes no token yet (M5-13), so this is what all of them say.
    if op.scope == Scope::Server && op.who != Who::Anyone && client.token.is_none() {
        let text = format!("Sign in to the server first: moot login {}", client.address.url);
        return Err(Failure::here(ErrorCode::Unauthorized, text));
    }
    Ok(client)
}

/// The server of an invite link. The link is a secret, so no other server sees it.
fn behind(link: &str, args: &ArgMatches) -> Result<Address, Failure> {
    let not_one = "This is no invite link. One looks like https://chat.example.com/harbour-bikes/invite#…";
    let place = link.trim().split('#').next().and_then(|place| place.strip_suffix("/invite"));
    let server = place.and_then(|place| workspace_url(place).ok()).filter(|(_, workspace)| workspace.is_some());
    let (server, _) = server.ok_or_else(|| Failure::here(ErrorCode::Invalid, not_one).at("url"))?;
    match args.get_one::<(String, Option<String>)>("server") {
        Some((typed, _)) if *typed != server => {
            Err(Failure::here(ErrorCode::Invalid, format!("This link is for {server}.")).at("url"))
        }
        _ => Ok(server.into()),
    }
}

/// A workspace, or the server.
pub struct Address {
    /// What people call it, and what its token is kept under.
    pub url: String,
    /// The server of a project: where it really listens.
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

    /// Whether that is this machine, however somebody named it: a project, a login, `--server` or a link.
    fn is_local(&self) -> bool {
        let url = reqwest::Url::parse(self.real()).ok();
        url.as_ref().and_then(|url| url.host_str()).is_some_and(|host| {
            let ip = host.trim_matches(['[', ']']).parse::<IpAddr>();
            host == "localhost" || ip.is_ok_and(|ip| ip.is_loopback())
        })
    }
}

impl From<String> for Address {
    fn from(url: String) -> Self {
        Self { url, here: None }
    }
}

/// Where an operation goes: contract.md, section 1, "Which server a command means".
pub fn address(scope: Scope, who: Who, args: &ArgMatches) -> Result<Address, Failure> {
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
        None => match stored()? {
            Some(last) => last,
            None if who == Who::Anyone => (HERE.into(), None),
            None => {
                let text = "Sign in first: moot login https://chat.example.com/harbour-bikes, with the address of your \
                            workspace.";
                return Err(Failure::here(ErrorCode::Unauthorized, text));
            }
        },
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
        // To a proxy `localhost` is itself. And it would see the token, or the secret in a link.
        let http = if address.is_local() { http.no_proxy() } else { http };
        let http = http
            .timeout(Duration::from_secs(30))
            // moot never sends one, and it could lead to another server, with the token.
            .redirect(Policy::none())
            .build()
            .map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))?;
        Ok(Self { http, address, token })
    }

    /// With what `moot login` stored for exactly this address: that of a workspace is not for its server, nor for another one.
    pub fn signed_in(self) -> Result<Self, Failure> {
        let token = Logins::load()?.token(&self.address.url).map(str::to_string);
        Ok(Self { token, ..self })
    }

    /// The token was good once.
    pub fn ended(&self) -> String {
        format!("Your token does not work any more. Sign in again: moot login {}", self.address.url)
    }

    pub async fn call(&self, id: &str, input: &Value) -> Result<Value, Failure> {
        let (Self { http, address, token }, url) = (self, &self.address.url);
        let away = |e: reqwest::Error| {
            let mut cause: &dyn Error = &e;
            while let Some(deeper) = cause.source() {
                cause = deeper;
            }
            let text = format!("Can’t reach moot at {url}: {cause}. Is it running? --server names another one.");
            Failure::here(ErrorCode::Unavailable, text)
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
        Err(match serde_json::from_slice(&body) {
            Ok(ErrorBody { error }) => {
                let failure = Failure { error, status: Some(status.as_u16()) };
                match (failure.code(), token) {
                    (ErrorCode::Unauthorized, None) => failure.saying(format!("Sign in first: moot login {url}")),
                    (ErrorCode::Unauthorized, Some(_)) => failure.saying(self.ended()),
                    _ => failure,
                }
            }
            // Such as the page of a proxy that stands in front of a moot that is down.
            Err(_) => {
                let code = if status.is_server_error() { ErrorCode::Unavailable } else { ErrorCode::Internal };
                let text = format!("What answers at {url} is not moot (status {status}). --server names another one.");
                Failure::here(code, text)
            }
        })
    }
}

/// What a command could not do, and why.
#[derive(Debug)]
pub struct Failure {
    error: ApiError,
    /// `None`: it is not from the server.
    status: Option<u16>,
}

impl Failure {
    pub fn here(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { error: ApiError::new(code, message), status: None }
    }

    /// Which field is at fault.
    fn at(self, field: &str) -> Self {
        Self { error: self.error.at(field), ..self }
    }

    pub fn code(&self) -> ErrorCode {
        self.error.code
    }

    pub fn message(&self) -> &str {
        &self.error.message
    }

    /// Whether the same may work later.
    pub fn is_for_now(&self) -> bool {
        exit(self.error.code) == 6
    }

    /// The same, in words for a terminal.
    pub fn saying(mut self, message: String) -> Self {
        self.error.message = message;
        self
    }

    pub fn print(&self, as_json: bool) -> ExitCode {
        let ApiError { code, message, field, .. } = &self.error;
        let exit = exit(*code);
        if as_json {
            let error = json!({
                "code": code, "message": message, "field": field, "status": self.status, "retryable": self.is_for_now(),
            });
            log(show::json(&json!({ "error": error })));
        } else {
            log(plain(message));
        }
        ExitCode::from(exit)
    }
}

fn exit(code: ErrorCode) -> u8 {
    match code {
        ErrorCode::Internal => 1,
        ErrorCode::Invalid | ErrorCode::TooLarge => 2,
        ErrorCode::Unauthorized | ErrorCode::Forbidden => 3,
        ErrorCode::NotFound | ErrorCode::Gone => 4,
        ErrorCode::Conflict => 5,
        ErrorCode::RateLimited | ErrorCode::Unavailable => 6,
    }
}

/// What clap found wrong with the command line. Also the way out of `--help` and `--version`.
pub fn usage(e: &clap::Error) -> ExitCode {
    let mut typed: Vec<_> = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect();
    typed.truncate(typed.iter().position(|arg| arg == "--").unwrap_or(typed.len()));
    // clap stopped before it knew the flags.
    let as_json = typed.iter().any(|arg| arg == "--json");
    let is_page = e.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand;
    if !e.use_stderr() || is_page && !as_json {
        e.exit();
    }
    help::wrong(e, typed.into_iter()).print(as_json)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;

    use moot_api::Title;
    use moot_server::{Settings, store};
    use serde_json::Map;

    use super::*;

    /// The words that `moot` gets in an example. Between double quotes a space is text, and what stands before a `|` or behind a
    /// `<` is of the shell.
    fn words(example: &str) -> Vec<&str> {
        let own = example.rsplit(" | ").next().unwrap().split(" < ").next().unwrap();
        let parts = own.split('"').enumerate();
        let words = parts.flat_map(|(i, part)| match i % 2 {
            1 => vec![part],
            _ => part.split_whitespace().collect(),
        });
        words.collect()
    }

    fn tree() -> Command {
        let mut root = crate::command();
        root.build();
        root
    }

    /// What clap makes of an example.
    fn read(root: &Command, example: &str) -> ArgMatches {
        let read = root.clone().try_get_matches_from(words(example));
        read.unwrap_or_else(|e| panic!("`{example}` does not work: {e}"))
    }

    fn page(command: &Command) -> String {
        command.clone().render_long_help().to_string()
    }

    fn properties(op: &Op) -> Map<String, Value> {
        op.input_schema().get("properties").and_then(Value::as_object).cloned().unwrap_or_default()
    }

    /// The table and the commands are the same, both ways: contract.md, section 1, "The same in all three".
    #[test]
    fn every_row_is_a_command() {
        let root = tree();
        root.clone().debug_assert();
        let nouns: BTreeSet<_> = NOUNS.iter().map(|noun| noun.name).collect();
        let of_nouns = root.get_subcommands().filter(|one| nouns.contains(one.get_name()));
        let commands = of_nouns.flat_map(|noun| noun.get_subcommands().map(move |verb| (noun, verb)));
        let mut rest: BTreeSet<_> = OPS.iter().map(|op| op.id).collect();
        for (noun, command) in commands {
            let id = format!("{}.{}", noun.get_name(), command.get_name().replace('-', "_"));
            let op = op(&id).unwrap_or_else(|| panic!("{id} is no operation"));
            assert!(rest.remove(op.id), "{id} is there twice");
            has_every_field(op, command);

            let page = page(command);
            assert_eq!(command.get_about().unwrap().to_string(), op.summary());
            assert!(page.starts_with(op.summary()) && page.contains(&op.details()), "{page}");
            assert!(op.examples().all(|example| page.contains(&format!("\n  {example}\n"))), "{page}");
            assert!(page.contains("With every command:\n      --server <url>"), "{page}");
            let example = read(&root, op.examples().next().unwrap());
            let (noun, args) = example.subcommand().unwrap();
            assert_eq!(super::meant(noun, args).unwrap().0.id, op.id, "its first example is that of another one");
        }
        assert!(rest.is_empty(), "no command: {rest:?}");
    }

    /// A place or a flag for each field and nothing else, and all that the schema says of it.
    fn has_every_field(op: &Op, command: &Command) {
        let (id, properties) = (op.id, properties(op));
        let own = ["json", "server", "help"];
        let typed = command.get_arguments().map(|arg| arg.get_id().as_str()).filter(|name| !own.contains(name));
        let fields: BTreeSet<_> = properties.keys().map(String::as_str).collect();
        assert_eq!(
            typed.collect::<BTreeSet<_>>(),
            fields,
            "{id}: a field that cannot be typed: see `shape` in args.rs"
        );
        let schema = op.input_schema();
        let required: Vec<_> = schema.get("required").and_then(Value::as_array).into_iter().flatten().collect();
        for (name, field) in &properties {
            let arg = command.get_arguments().find(|arg| arg.get_id() == name).unwrap();
            let place = op.positional.iter().position(|one| one == name).map(|i| i + 1);
            assert_eq!(arg.get_index(), place, "{id}: {name}");
            let without = name.replace("_ids", "s").replace("_id", "").replace('_', "-");
            assert_eq!(arg.get_long(), place.is_none().then_some(without.as_str()), "{id}: {name}");
            assert_eq!(arg.is_required_set(), required.iter().any(|one| *one == name), "{id}: {name}");
            let help = arg.get_help().unwrap().to_string();
            assert!(help.starts_with(field["description"].as_str().unwrap()), "{id}: {name}: {help}");
            for (key, says) in [("default", "default: "), ("maximum", "at most ")] {
                let value = field[key].as_i64().map(|n| n.to_string()).or(field[key].as_str().map(str::to_string));
                let value = value.filter(|value| !value.is_empty());
                assert!(value.is_none_or(|value| help.contains(&format!("{says}{value}"))), "{id}: {name}: {help}");
            }
            // A number takes a number, and a choice what can be chosen.
            let text = field.to_string();
            let takes = |typed: &str| {
                let alone = if arg.is_positional() { arg.clone().index(1) } else { arg.clone() };
                let one = Command::new("x").no_binary_name(true).arg(alone);
                let typed = arg.get_long().map(|long| format!("--{long}")).into_iter().chain([typed.to_string()]);
                one.try_get_matches_from(typed).is_ok()
            };
            let is_text = text.contains(r#""type":"string""#) || text.contains(r#"["string","null"]"#);
            if text.contains(r#""enum""#) || !is_text {
                assert!(!takes("neither-of-them"), "{id}: {name} takes anything");
            }
            if !text.contains(r#""enum""#) && text.contains("integer") {
                assert!(takes("7"), "{id}: {name} takes no number");
            }
        }
    }

    /// Every one can be typed as it stands there, and is about people and channels of the demo, or of an example before it.
    #[tokio::test]
    async fn every_example_works_in_the_demo() {
        let demo = moot_server::demo::server(Settings::default()).await.unwrap();
        let store = demo.at("harbour-bikes").store;
        let there = store.read(|tx| {
            let users = store::users(tx, 0, 1000)?;
            let mia = users.iter().find(|user| user.handle == "mia").map_or(0, |mia| mia.id);
            let channels = store::channels(tx, mia, true, 0, 1000)?;
            Ok((users.into_iter().map(|user| user.handle), channels.into_iter().filter_map(|one| one.name)))
        });
        let (users, channels) = there.await.unwrap();
        let (mut users, mut channels): (BTreeSet<_>, BTreeSet<_>) = (users.collect(), channels.collect());
        assert!(users.len() > 10 && channels.len() > 5);
        let root = tree();
        let short = SHORT.iter().flat_map(|(.., examples)| examples.iter().copied());
        for example in OPS.iter().flat_map(Op::examples).chain(short) {
            let args = read(&root, example);
            let (name, args) = args.subcommand().unwrap();
            let (op, args) = super::meant(name, args).unwrap();
            let input = args::to_input(&op.input_schema(), op.positional, args);
            let texts = |fields: &[&str]| -> Vec<String> {
                let all = fields.iter().flat_map(|field| match &input[*field] {
                    Value::Array(all) => all.clone(),
                    one => vec![one.clone()],
                });
                all.filter_map(|one| Some(one.as_str()?.to_string())).collect()
            };
            // What it makes, or gives another name.
            match op.id {
                "channel.create" | "channel.update" => channels.extend(texts(&["name"])),
                "user.create_bot" | "account.update" => users.extend(texts(&["handle"])),
                _ => {}
            }
            for channel in texts(&["channel"]) {
                match channel.strip_prefix('@') {
                    Some(who) => assert!(users.contains(who), "{example}: nobody is called {who}"),
                    None => assert!(channels.contains(&channel), "{example}: there is no channel {channel}"),
                }
            }
            for who in texts(&["user", "users", "author", "account"]) {
                assert!(users.contains(&who), "{example}: nobody is called {who}");
            }
        }
    }

    /// Those that contract.md, section 1, lists and no other, with texts of the same form.
    #[test]
    fn the_commands_made_by_hand() {
        let root = tree();
        let contract = include_str!("../../../docs/design/contract.md");
        let list = contract.split("**Made by hand** are only").nth(1).unwrap().split("and later").next().unwrap();
        let list: BTreeSet<_> = list.split('`').skip(1).step_by(2).collect();
        let is_made = |name: &str| {
            !SHORT.iter().any(|(short, ..)| *short == name)
                && !NOUNS.iter().any(|noun| noun.name == name)
                && name != "help"
        };
        let by_hand: Vec<_> = root.get_subcommands().filter(|one| is_made(one.get_name())).collect();
        assert_eq!(by_hand.iter().map(|one| one.get_name()).collect::<BTreeSet<_>>(), list);

        for command in by_hand {
            let (name, page) = (command.get_name(), page(command));
            let line = command.get_about().unwrap().to_string();
            let first = line.split(' ').next().unwrap();
            assert!(["Sign", "Print", "Run", "Create", "Start", "Stop", "Show"].contains(&first), "{name}: {line}");
            assert!(line.chars().count() <= 62 && !line.ends_with('.'), "{name}: {line}");
            let details = page.split("\n\n").nth(1).unwrap();
            assert!(details.starts_with("Usage: ") || details.ends_with('.'), "{name}: whole sentences: {details}");
            for arg in
                command.get_arguments().filter(|arg| !["server", "json", "help"].contains(&arg.get_id().as_str()))
            {
                let text = arg.get_help().unwrap().to_string();
                let text = text.split(" [default").next().unwrap();
                assert!(text.chars().count() <= 125 && !text.ends_with('.') && !text.contains('`'), "{name}: {text}");
            }
            let examples = page.split("Examples:\n").nth(1).unwrap().split("\n\n").next().unwrap();
            for example in examples.lines().map(str::trim) {
                assert_eq!(read(&root, example).subcommand_name(), Some(name), "{example}");
            }
            let asks = !crate::ASK_NO_SERVER.contains(&name);
            assert_eq!(page.contains("--server"), asks && name != "login", "{page}");
        }
    }

    #[test]
    fn the_first_page() {
        let (root, page) = (tree(), page(&tree()));
        let titles = Title::ALL.iter().map(|title| page.find(&format!("\n{}:\n", title.text())).unwrap());
        assert!(titles.len() == 7 && titles.is_sorted());
        for command in root.get_subcommands().filter(|one| one.get_name() != "help") {
            let line = format!("\n  {:12}  {}\n", command.get_name(), command.get_about().unwrap());
            assert_eq!(page.matches(&line).count(), 1, "{line}");
        }
        // What one can do there, and never the list of its commands.
        for noun in NOUNS {
            let verbs: Vec<_> = OPS.iter().filter(|op| op.parts().0 == noun.name).map(|op| op.parts().1).collect();
            let words = noun.text.to_lowercase().replace([',', ':'], "");
            let is_list = words.split(' ').all(|word| word == "and" || verbs.iter().any(|verb| kebab(verb) == word));
            assert!(!is_list, "{}: {}", noun.name, noun.text);
        }
    }

    /// The short forms are the same operations with the same arguments. No old name is left.
    #[test]
    fn short_forms() {
        let root = tree();
        for (typed, id) in [
            ("moot send general hi --thread 3", "message.send"),
            ("moot send @ben -", "message.send"),
            ("moot send general --files 3 --files 4", "message.send"),
            ("moot read #general --thread 3 --limit 5 --json", "message.list"),
            ("moot channels --include-archived", "channel.list"),
            ("moot search summer fair --channel general --from 3d", "message.search"),
        ] {
            let args = root.clone().try_get_matches_from(typed.split(' ')).unwrap();
            let (name, args) = args.subcommand().unwrap();
            assert_eq!(super::meant(name, args).unwrap().0.id, id, "{typed}");
            let command = root.find_subcommand(name).unwrap();
            assert!(page(command).contains(&format!(" Short for {}.", long(op(id).unwrap()))));
            has_every_field(op(id).unwrap(), command);
        }
        for wrong in [
            "moot send",
            "moot send general two words",
            "moot read",
            "moot channels general",
            "moot log general",
            "moot find rack",
            "moot search",
            "moot message send hi --channel general",
            "moot message list --channel general",
            "moot message send general hi --thread-id 3",
            "moot workspace update New",
            "moot account update mia",
            "moot channel set-notify general",
        ] {
            assert!(root.clone().try_get_matches_from(wrong.split(' ')).is_err(), "{wrong}");
        }
    }

    /// People and agents type them as they stand there. What is in angle brackets is an id.
    #[test]
    fn every_command_of_the_skill_and_the_readme() {
        let skill = include_str!("../../../skills/moot/SKILL.md");
        // A line of somebody else's text can end a heredoc, and what follows it runs.
        assert!(!skill.contains("<<"));
        for (page, least) in [(skill, 12), (include_str!("../../../README.md"), 4)] {
            let mut in_block = false;
            let mut commands = Vec::new();
            for line in page.lines() {
                match line.trim_start().starts_with("```") {
                    true => in_block = !in_block,
                    false if in_block => commands.push(line.split(" #").next().unwrap()),
                    false => commands.extend(line.split('`').skip(1).step_by(2)),
                }
            }
            let commands: Vec<_> =
                commands.into_iter().filter(|command| words(command).first() == Some(&"moot")).collect();
            assert!(commands.len() >= least, "{commands:?}");
            for command in commands {
                let typed = words(command).into_iter().map(|word| if word.starts_with('<') { "1" } else { word });
                if let Err(e) = crate::command().try_get_matches_from(typed) {
                    let is_page = [ErrorKind::DisplayHelp, ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand];
                    assert!(is_page.contains(&e.kind()), "{command}: {e}");
                }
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
        assert_eq!(rows.len(), 10);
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
