//! The CLI made from the operation table: `moot server info` calls `server.info` on a server, and `moot user list` calls
//! `user.list` in a workspace.

use std::error::Error;
use std::io::{BufRead, IsTerminal, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::error::ErrorKind;
use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::{About, ApiError, ErrorCode, NOUNS, OPS, Op, Scope, Who};
use moot_server::{auth, log};
use reqwest::redirect::Policy;
use serde_json::{Map, Value, json};

use crate::args::{self, kebab};
use crate::files;
use crate::help;
use crate::login::{Logins, is_server};
use crate::project::Project;
use crate::serve::{home, workspace_url};
use crate::show::{self, Names, plain};

/// Where a server listens when nobody says something else.
pub const HERE: &str = "http://localhost:8484";

/// What people type all day: an operation under a short name, with its texts and its arguments.
const SHORT: [(&str, &str, &[&str]); 5] = [
    ("read", "message.list", &["moot read website --limit 20", "moot read website --thread 4210"]),
    ("search", "message.search", &["moot search bike rack", "moot search invoice --author tom --from 7d"]),
    (
        "send",
        "message.send",
        &[
            "moot send website \"The new rack is in.\"",
            "git log -1 | moot send @tom -",
            "moot send website \"The drawing.\" --files plan.pdf",
        ],
    ),
    ("channels", "channel.list", &["moot channels"]),
    ("download", "file.download", &["moot download 12", "moot download 12 plans/new.pdf"]),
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
    let mut command = command.args(args::from_schema(op.id, &op.input_schema(), op.positional)).arg(as_json());
    // Where the file goes is of this computer, so the server does not know it.
    if op.id == "file.download" {
        let text = "Where to save it. - prints it [default: its own name, in this folder]";
        command = command.arg(Arg::new("path").index(op.positional.len() + 1).help(text));
    }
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
        let ids = files::send_paths(&client, op, &mut input).await?;
        let output = match op.id {
            "message.send" => send(&client, input, &ids).await?,
            // With `content` the name is only a name.
            "file.upload" if input["content"].is_null() => files::upload(&client, input).await?,
            "file.download" => {
                let path = args.get_one::<String>("path").map(String::as_str);
                match files::download(&client, op, input, path).await? {
                    Some(output) => output,
                    None => return Ok((String::new(), None)),
                }
            }
            _ => match client.call(op.id, &input).await {
                Err(e) if !as_json && e.link().is_some() => ask_a_person(&client, op.id, input, e).await?,
                Err(e) if !as_json && at_a_terminal() => {
                    let Some(about) = e.about() else { return Err(e) };
                    if !go_on(&about) {
                        return Err(Failure::here(ErrorCode::Invalid, "Nothing happened."));
                    }
                    // What was shown, and not what was typed: somebody can have given that name to another channel meanwhile.
                    let mut input = Value::Object(about.input);
                    input["sure"] = true.into();
                    client.call(op.id, &input).await?
                }
                done => done?,
            },
        };
        if as_json {
            return Ok((show::json(&output) + "\n", None));
        }
        if let ("file.download", Some(path)) = (op.id, output["path"].as_str()) {
            return Ok((plain(path) + "\n", None));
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
    // Else the input goes to a server that refuses it.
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
            [] if project.has_people()? => Err(Failure::here(
                ErrorCode::NotFound,
                format!("There is no workspace here. Sign in with moot login {url}, then run moot workspace create."),
            )),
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

/// Nobody said where, and the last login is signed out. That of a server can be left: then nobody needs another token for it.
fn no_last(scope: Scope, logins: &Logins) -> Failure {
    let servers: Vec<_> = logins.urls().filter(|url| is_server(url)).map(|url| format!("--server {url}")).collect();
    if scope == Scope::Workspace || servers.is_empty() {
        return nobody(scope);
    }
    Failure::here(ErrorCode::Invalid, format!("Say which server: {}", servers.join(", or ")))
}

/// Nobody said where, and nobody is signed in.
pub fn nobody(scope: Scope) -> Failure {
    let text = match scope {
        Scope::Workspace => {
            "Sign in first: moot login https://chat.example.com/harbour-bikes, with the address of your workspace."
        }
        Scope::Server => {
            "Sign in to the server first: moot login https://chat.example.com, with the address of your server."
        }
    };
    Failure::here(ErrorCode::Unauthorized, text)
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
    let (server, workspace) = match typed {
        Some(typed) => typed.clone(),
        None => {
            let logins = Logins::load()?;
            match logins.last().and_then(|url| workspace_url(url).ok()) {
                Some(last) => last,
                None if who == Who::Anyone => (HERE.into(), None),
                None => return Err(no_last(scope, &logins)),
            }
        }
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

/// Whether somebody is there to ask. A program gets the refusal.
fn at_a_terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// Shows what a command would do, and asks whether to.
fn go_on(about: &About) -> bool {
    log(plain(&about.question()));
    about.below().for_each(|line| log(plain(&line)));
    let (mut stderr, mut answer) = (std::io::stderr(), String::new());
    let _ = write!(stderr, "Go on? [y/N] ").and_then(|()| stderr.flush());
    let read = std::io::stdin().lock().take(100).read_line(&mut answer);
    read.is_ok() && matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

/// How long a question can be open, and a little more.
const OPEN: Duration = Duration::from_secs(11 * 60);
const BETWEEN: Duration = Duration::from_secs(2);

/// Says where somebody can say yes, and waits until they did: contract.md, section 1, "A person says yes". Without a terminal there is nobody
/// to wait for, and the same command goes on later.
async fn ask_a_person(client: &Client, id: &str, mut input: Value, failure: Failure) -> Result<Value, Failure> {
    let (Some((link, question)), Some(about)) = (failure.link(), failure.about()) else { return Err(failure) };
    let (link, question) = (link.to_string(), question.to_string());
    if !at_a_terminal() {
        return Err(failure);
    }
    log(plain(&about.question()));
    about.below().for_each(|line| log(plain(&line)));
    log(plain(&format!("Say yes in the browser: {link}")));
    log("You can stop waiting with Ctrl+C. The question stays for 10 minutes.");
    input["question"] = question.into();
    let since = Instant::now();
    loop {
        tokio::time::sleep(BETWEEN).await;
        match client.call(id, &input).await {
            // Also when the server is away for a moment: the answer is still there after it.
            Err(e) if (e.link().is_some() || e.is_for_now()) && since.elapsed() < OPEN => {}
            done => return done,
        }
    }
}

/// What was typed, with the question behind it, to paste into a shell.
fn again(typed: impl Iterator<Item = String>, question: &str) -> String {
    let mut words = vec!["moot".to_string()];
    let mut typed = typed.skip(1);
    while let Some(word) = typed.next() {
        match word.as_str() {
            "--question" => drop(typed.next()),
            _ if word.starts_with("--question=") => {}
            _ => words.push(quoted(&word)),
        }
    }
    let end = words.iter().position(|word| word == "--").unwrap_or(words.len());
    words.splice(end..end, ["--question".into(), quoted(question)]);
    words.join(" ")
}

fn quoted(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_=./:@,+%".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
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
        let http = http(&address, Some(Duration::from_secs(30)))?;
        Ok(Self { http, address, token })
    }

    /// For the bytes of a file: whoever uses it looks whether they move.
    pub fn without_a_clock(&self) -> Result<reqwest::Client, Failure> {
        http(&self.address, None)
    }

    /// A whole address of this server that an operation gave. It is asked where this client asks, whatever name `MOOT_URL` puts in
    /// there: so its key goes to no other server.
    pub fn behind_the_same(&self, given: &Value) -> Result<reqwest::Url, Failure> {
        let given = given.as_str().and_then(|url| reqwest::Url::parse(url).ok());
        let url = given.zip(reqwest::Url::parse(self.address.real()).ok()).map(|(given, mut here)| {
            here.set_path(given.path());
            here.set_query(given.query());
            here
        });
        let text = format!("What answers at {} gives no address for a file.", self.address.url);
        url.ok_or_else(|| Failure::here(ErrorCode::Internal, text))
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
        let mut request = self.http.post(format!("{}/api/v1/{id}", self.address.real())).json(input);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        self.read(request.send().await.map_err(|e| self.away(&e))?).await
    }

    /// No answer came, or not all of it.
    pub fn away(&self, e: &reqwest::Error) -> Failure {
        let mut cause: &dyn Error = e;
        while let Some(deeper) = cause.source() {
            cause = deeper;
        }
        // The library says "deadline has elapsed" for some of them.
        let cause = if e.is_timeout() { "it did not answer in time".into() } else { cause.to_string() };
        let url = &self.address.url;
        let text = format!("Can’t reach moot at {url}: {cause}. Is it running? --server names another one.");
        Failure { unsure: !e.is_connect(), ..Failure::here(ErrorCode::Unavailable, text) }
    }

    /// What the server answered, or why it did not do it.
    pub async fn read(&self, answer: reqwest::Response) -> Result<Value, Failure> {
        let (Self { token, .. }, url) = (self, &self.address.url);
        let status = answer.status();
        let body = answer.bytes().await.map_err(|e| self.away(&e))?;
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

/// `whole`: how long a request and its answer may take together.
fn http(address: &Address, whole: Option<Duration>) -> Result<reqwest::Client, Failure> {
    // So that whoever is asked to say yes sees that a terminal asked.
    let http = reqwest::Client::builder().user_agent(concat!("moot/", env!("CARGO_PKG_VERSION")));
    // To a proxy `localhost` is itself. And it would see the token, or the secret in a link.
    let http = if address.is_local() { http.no_proxy() } else { http };
    let http = match whole {
        Some(whole) => http.timeout(whole),
        None => http,
    };
    // The shorter one, so that an address where nobody answers is known as one where nothing was sent.
    let http = http.connect_timeout(Duration::from_secs(10));
    // moot never sends one, and it could lead to another server, with the token.
    http.redirect(Policy::none()).build().map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))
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

    /// Which field is at fault.
    pub fn at(mut self, field: &str) -> Self {
        self.error.insert("field".into(), field.into());
        self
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

    /// Where somebody has to say yes to it, and the secret that goes with the same call then.
    fn link(&self) -> Option<(&str, &str)> {
        Some((self.error.get("open_url")?.as_str()?, self.error.get("question")?.as_str()?))
    }

    /// What it would do, when the server wants to hear first that somebody means it.
    fn about(&self) -> Option<About> {
        let is_question = self.link().is_some() || self.error.get("field").is_some_and(|field| field == "sure");
        serde_json::from_value(self.error.get("about").filter(|_| is_question)?.clone()).ok()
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
        } else if let (Some((link, question)), Some(about)) = (self.link(), self.about()) {
            log(plain(&about.question()));
            about.below().for_each(|line| log(plain(&line)));
            log(plain(&format!("Say yes in the browser: {link}")));
            let typed = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned());
            log(plain(&format!("Then run this: {}", again(typed, question))));
        } else {
            log(plain(self.message()));
            self.about().iter().flat_map(About::below).for_each(|line| log(plain(&line)));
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

/// Sends a message, and once more when the line broke. The nonce makes that one message. `ids`: of its files, when a path was typed for
/// one of them. The same command again would upload that file once more, and with another file it is another message.
async fn send(client: &Client, mut input: Value, ids: &[i64]) -> Result<Value, Failure> {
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
    let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let how = match (input["nonce"].as_str().filter(|_| !typed), ids.as_str()) {
        (Some(nonce), "") => format!("To try again, add --nonce {nonce} to the same command."),
        (Some(nonce), ids) => format!(
            "To try again, add --nonce {nonce} to the same command, and write --files {ids} in place of the paths."
        ),
        (None, "") => "The same command again does not send it twice.".into(),
        (None, ids) => format!("To try again, write --files {ids} in place of the paths in the same command."),
    };
    let message = format!("{} It may have been sent. {how}", e.message());
    Err(Failure { twice: !typed || !ids.is_empty(), ..e.saying(message) })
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

    #[test]
    fn the_same_command_with_the_question() {
        let again = |typed: &[&str]| super::again(typed.iter().map(ToString::to_string), "q_1");
        for (typed, same) in [
            (&["/usr/bin/moot", "token", "create", "laptop"][..], "moot token create laptop --question q_1"),
            (&["moot", "token", "create", "my laptop"], "moot token create 'my laptop' --question q_1"),
            (&["moot", "token", "create", "$(x)’s it's"], "moot token create '$(x)’s it'\\''s' --question q_1"),
            // The one before is over.
            (
                &["moot", "invite", "create", "--question", "old", "--days=1"],
                "moot invite create --days=1 --question q_1",
            ),
            (&["moot", "invite", "create", "--question=old"], "moot invite create --question q_1"),
            (&["moot", "token", "create", "--", "-x"], "moot token create --question q_1 -- -x"),
        ] {
            assert_eq!(again(typed), same);
        }
    }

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
        let own = ["json", "server", "help", "path"];
        assert_eq!(command.get_arguments().any(|arg| arg.get_id() == "path"), id == "file.download", "{id}");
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
            // Where an upload goes, a path does too.
            let is_upload = field["format"] == "upload";
            if text.contains(r#""enum""#) || !is_text && !is_upload {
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
            // These two take the address itself.
            assert_eq!(page.contains("--server"), asks && !["login", "logout"].contains(&name), "{page}");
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
