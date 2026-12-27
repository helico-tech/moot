//! The CLI made from the operation table: `moot server info` calls `server.info` on a server, and `moot user list` calls
//! `user.list` in a workspace.

use std::error::Error;
use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;

use clap::parser::ValueSource;
use clap::{Arg, ArgAction, ArgMatches, Command};
use moot_api::{ApiError, ErrorBody, ErrorCode, OPS, Op, Scope};
use moot_server::log;
use reqwest::redirect::Policy;
use serde_json::{Value, json};

use crate::args::{self, kebab};
use crate::project::Project;
use crate::serve::{home, workspace_url};

/// The operations that are commands.
fn all() -> impl Iterator<Item = &'static Op> {
    OPS.iter().filter(|op| op.cli())
}

/// Adds a command for each of them, under its noun, and the flag that says which workspace they ask.
pub fn add_operations(root: Command) -> Command {
    let server = Arg::new("server")
        .long("server")
        .global(true)
        .value_name("url")
        .value_parser(workspace_url)
        .default_value("http://localhost:8484")
        .display_order(100)
        .help("The workspace that a command asks: https://chat.example.com/harbour-bikes");
    let mut root = root.arg(server);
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
        root = root.mut_subcommand(noun, |c| c.subcommand(command(op, verb)));
    }
    root
}

fn command(op: &Op, verb: &str) -> Command {
    let json = Arg::new("json").long("json").action(ArgAction::SetTrue).help("One compact line, for programs");
    Command::new(kebab(verb))
        .about(op.summary())
        .after_help(format!("Example: {}", op.example()))
        .args(args::from_schema(&op.input_schema(), op.positional))
        .arg(json)
}

fn find(noun: &str, verb: &str) -> Option<&'static Op> {
    let id = format!("{noun}.{}", verb.replace('-', "_"));
    all().find(|op| op.id == id)
}

/// Runs `moot <noun> <verb>`: the answer goes to stdout, what went wrong to stderr.
pub fn run(noun: &str, args: &ArgMatches) -> ExitCode {
    let Some((verb, args)) = args.subcommand() else { return ExitCode::FAILURE };
    let Some(op) = find(noun, verb) else { return ExitCode::FAILURE };
    let as_json = args.get_flag("json");
    let done = asked(op, args).and_then(|(url, here)| {
        let input = args::to_input(&op.input_schema(), args);
        ask(&url, here.as_deref(), op.id, &input)
    });
    match done {
        Ok(output) => {
            let text = if as_json { output.to_string() } else { format!("{output:#}") };
            // Not `println!`, which panics when the reader is gone: `moot user list | head -1`.
            let _ = writeln!(std::io::stdout(), "{text}");
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(as_json),
    }
}

/// Where an operation goes, and what people call that when it is the server of a project: `--server`, then the nearest `.moot`,
/// then the default.
fn asked(op: &Op, args: &ArgMatches) -> Result<(String, Option<String>), Failure> {
    let typed = args.value_source("server") == Some(ValueSource::CommandLine);
    let project = if typed { None } else { Project::find()? };
    let (server, workspace, here) = match (project, args.get_one::<(String, Option<String>)>("server")) {
        (Some(project), _) => {
            let addr = project.running()?;
            (format!("http://{addr}"), &None, Some(home(None, &addr.to_string())))
        }
        (None, Some((server, workspace))) => (server.clone(), workspace, None),
        (None, None) => return Err(Failure::here(ErrorCode::Invalid, "Say which server: --server <url>")),
    };
    match (op.scope, workspace) {
        (Scope::Server, _) => Ok((server, here)),
        (Scope::Workspace, Some(workspace)) => Ok((format!("{server}/{workspace}"), here)),
        (Scope::Workspace, None) => {
            let text = format!("Say which workspace: --server {}/<workspace>", here.unwrap_or(server));
            Err(Failure::here(ErrorCode::Invalid, text))
        }
    }
}

/// Calls an operation. `here`: what to call the server when it is that of this project: that one is never asked through a proxy.
pub fn ask(url: &str, here: Option<&str>, id: &str, input: &Value) -> Result<Value, Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let runtime = runtime.map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))?;
    runtime.block_on(call(url, here, id, input))
}

async fn call(url: &str, here: Option<&str>, id: &str, input: &Value) -> Result<Value, Failure> {
    let server = here.unwrap_or(url);
    let away = |e: reqwest::Error| {
        let mut cause: &dyn Error = &e;
        while let Some(deeper) = cause.source() {
            cause = deeper;
        }
        let text = format!("Can’t reach moot at {server}: {cause}. Is it running? --server names another one.");
        Failure::here(ErrorCode::Unavailable, text)
    };
    let client = reqwest::Client::builder();
    let client = if here.is_some() { client.no_proxy() } else { client };
    let client = client
        .timeout(Duration::from_secs(30))
        // moot never sends one, and it could lead to another server.
        .redirect(Policy::none())
        .build()
        .map_err(|e| Failure::here(ErrorCode::Internal, e.to_string()))?;
    let answer = client.post(format!("{url}/api/v1/{id}")).json(input).send().await.map_err(away)?;
    let status = answer.status();
    let body = answer.bytes().await.map_err(away)?;
    if status == 200
        && let Ok(output) = serde_json::from_slice(&body)
    {
        return Ok(output);
    }
    Err(match serde_json::from_slice(&body) {
        Ok(ErrorBody { error }) => Failure { error, status: Some(status.as_u16()) },
        // Such as the page of a proxy that stands in front of a moot that is down.
        Err(_) => {
            let code = if status.is_server_error() { ErrorCode::Unavailable } else { ErrorCode::Internal };
            let text = format!("What answers at {server} is not moot (status {status}). --server names another one.");
            Failure::here(code, text)
        }
    })
}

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

    pub fn print(&self, as_json: bool) -> ExitCode {
        let ApiError { code, message, field, .. } = &self.error;
        let exit = exit(*code);
        if as_json {
            let error = json!({
                "code": code, "message": message, "field": field, "status": self.status, "retryable": exit == 6,
            });
            log(plain(&json!({ "error": error }).to_string()));
        } else {
            log(plain(message));
        }
        ExitCode::from(exit)
    }
}

/// Text of others as one line that does nothing to the terminal: control characters, and those that turn the direction of
/// what follows, become escapes. JSON stays JSON: it has them inside its strings only.
// shortcut: for what went wrong only, use it for all output with M5-04
pub fn plain(text: &str) -> String {
    let acts = |c: char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let mut plain = String::with_capacity(text.len());
    for c in text.chars() {
        if acts(c) { plain.push_str(&format!("\\u{:04x}", u32::from(c))) } else { plain.push(c) }
    }
    plain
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

        let made_by_hand = ["serve", "init", "start", "stop", "status", "logs", "setup-link", "sign-in-link", "help"];
        let nouns = root.get_subcommands().filter(|noun| !made_by_hand.contains(&noun.get_name()));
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

    #[test]
    fn an_error_does_nothing_to_the_terminal() {
        let hostile = "a\u{1b}[2J\r\nb\u{9b}2J\u{202e}c\u{2066}d“é”\u{7f}";
        let escaped = "a\\u001b[2J\\u000d\\u000ab\\u009b2J\\u202ec\\u2066d“é”\\u007f";
        assert_eq!(plain(hostile), escaped);
        let json = plain(&json!({ "message": hostile }).to_string());
        assert!(!json.contains(|c: char| c.is_control() || c == '\u{202e}' || c == '\u{2066}'), "{json:?}");
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), json!({ "message": hostile }));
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
