//! The CLI reference uses the same built tree as the parser, including hidden and inherited arguments.

use std::collections::BTreeSet;

use clap::{Arg, ArgAction, Command};
use moot_api::{OPS, Op, Scope};
use moot_server::settings::{ALL, LONGEST};
use serde_json::{Value, json};

pub(super) fn records() -> Vec<Value> {
    let mut root = crate::command();
    // Build the first page as for a real invocation before asking for the full tree. Otherwise clap
    // replaces the argument of `help` with a copy of every command, for shell completion.
    let first = root.render_long_help().to_string();
    root.build();
    let mut records = Vec::new();
    visit(&mut root, &first, &mut records);
    let names: BTreeSet<_> = records.iter().map(|row| row["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), records.len(), "duplicate command path");
    for op in OPS {
        assert!(names.contains(op.command().as_str()), "missing command for {}", op.id);
    }
    records
}

fn visit(command: &mut Command, first: &str, records: &mut Vec<Value>) {
    let name = command.get_bin_name().unwrap_or(command.get_name()).to_owned();
    let page = command.render_long_help().to_string();
    let purpose = if name == "moot" {
        first.lines().next().unwrap().to_owned()
    } else {
        command.get_about().unwrap_or_else(|| panic!("{name}: missing purpose")).to_string()
    };
    let usage =
        page.lines().find_map(|line| line.strip_prefix("Usage: ")).unwrap_or_else(|| panic!("{name}: no usage"));
    assert!(usage.starts_with(&name), "{name}: {usage}");
    let intro = page.split_once("Usage: ").unwrap().0.trim();
    let details = intro.strip_prefix(&purpose).unwrap_or_else(|| panic!("{name}: {intro}")).trim();
    // Short forms are commands in their own right. Their help names the long form.
    let target = details.rsplit_once("Short for ").map(|(_, long)| long.trim_end_matches('.')).unwrap_or(&name);
    let op = OPS.iter().find(|op| op.command() == target);
    if let Some(op) = op {
        assert_eq!(purpose, op.summary(), "{name}");
    } else {
        assert_eq!(target, name, "unknown short form");
    }
    let example = example(command, &name, op);
    let arguments = arguments(command, first, op);
    let rules = rules(command, details, op);
    for text in [purpose.as_str(), usage, &example, &arguments, &rules] {
        assert!(!text.trim().is_empty(), "{name}: missing CLI metadata");
    }
    records.push(json!({"name": name, "purpose": purpose, "usage": usage, "example": example,
                        "arguments": arguments, "rules": rules}));
    if command.get_name() != "help" {
        for child in command.get_subcommands_mut() {
            visit(child, first, records);
        }
    }
}

fn example(command: &Command, name: &str, op: Option<&Op>) -> String {
    if name == "moot help" {
        return format!("moot help {}", OPS[0].command().strip_prefix("moot ").unwrap());
    }
    if command.is_subcommand_required_set() {
        return format!("{name} --help");
    }
    let after = command.get_after_help().unwrap_or_else(|| panic!("{name}: no examples")).to_string();
    let mut examples =
        after.strip_prefix("Examples:\n").unwrap().lines().take_while(|line| !line.is_empty()).map(str::trim);
    let text = if name == "moot serve" { examples.find(|line| *line == "moot serve --demo") } else { examples.next() };
    let text = text.unwrap_or_else(|| panic!("{name}: missing example"));
    assert!(text == name || text.starts_with(&format!("{name} ")), "{name}: {text}");
    assert!(!text.split_whitespace().any(|word| word == "--sure"), "{name}: confirms a change");
    if let Some(op) = op.filter(|op| op.command() == name) {
        assert_eq!(Some(text), op.examples().next(), "{name}");
    }
    text.to_owned()
}

fn arguments(command: &Command, first: &str, op: Option<&Op>) -> String {
    let schema = op.map(|op| Value::Object(op.input_schema())).unwrap_or_default();
    let mut args: Vec<_> = command.get_arguments().collect();
    args.sort_by_key(|arg| arg.get_index().unwrap_or(usize::MAX));
    if let Some(fields) = schema["properties"].as_object() {
        for (field, property) in fields {
            assert!(args.iter().any(|arg| arg.get_id() == field), "missing argument for {field}");
            assert!(property["description"].as_str().is_some_and(|s| !s.is_empty()), "no description for {field}");
        }
    }
    let mut lines = Vec::new();
    if command.is_subcommand_required_set() {
        let choices = command
            .get_subcommands()
            .flat_map(|child| std::iter::once(child.get_name()).chain(child.get_all_aliases()))
            .collect::<Vec<_>>();
        let place = if command.get_name() == "moot" { "<command>" } else { "<COMMAND>" };
        lines.push(format!("- `{place}` (required): Choose one of `{}`.", choices.join("`, `")));
    }
    for arg in args {
        let id = arg.get_id().as_str();
        let field = &schema["properties"][id];
        let mut names = vec![arg.to_string()];
        if let Some(short) = arg.get_short().filter(|_| arg.get_long().is_some()) {
            names.push(format!("-{short}"));
        }
        names.extend(arg.get_all_short_aliases().into_iter().flatten().map(|a| format!("-{a}")));
        names.extend(arg.get_all_aliases().into_iter().flatten().map(|a| format!("--{a}")));
        let mut notes = Vec::new();
        if let Some(index) = arg.get_index() {
            notes.push(format!("position {index}"));
        }
        let required = match (command.get_name(), id) {
            (_, "server") if local(command) => "refused",
            ("login", "address") => "required unless `--server` is given",
            _ if arg.is_required_set() => "required",
            _ => "optional",
        };
        notes.push(required.into());
        if arg.is_global_set() {
            notes.push(if command.get_name() == "moot" { "global" } else { "inherited" }.into());
        }
        if matches!(arg.get_action(), ArgAction::Append) {
            notes.push(if arg.is_positional() { "takes multiple values" } else { "repeatable" }.into());
        }
        for other in command.get_arg_conflicts_with(arg) {
            notes.push(format!("conflicts with `{other}`"));
        }
        let choices = arg.get_possible_values();
        if !choices.is_empty() {
            let list = choices.iter().flat_map(|v| v.get_name_and_aliases()).collect::<Vec<_>>();
            if !names[0].contains(&list.join("|")) {
                notes.push(format!("choices: `{}`", list.join("`, `")));
            }
        }
        let help = argument_help(command, arg, first);
        if !help.contains("[default:") {
            if let Some(default) = field.get("default") {
                notes.push(format!("default: `{default}`"));
            } else if !arg.get_default_values().is_empty() {
                let values = arg.get_default_values().iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>();
                notes.push(format!("default: `{}`", values.join("`, `")));
            }
        }
        if let Some(min) = field.get("minimum") {
            notes.push(format!("at least {min}"));
        }
        if let Some(max) = field.get("maximum")
            && !help.contains(&format!("at most {max}"))
        {
            notes.push(format!("at most {max}"));
        }
        if let Some(pattern) = field["pattern"].as_str() {
            notes.push(format!("pattern: `{pattern}`"));
        }
        if local(command) {
            if let Some(setting) = ALL.iter().find(|setting| setting.key() == id) {
                notes.push(setting.values().trim_end_matches('.').into());
            } else if id == "config" {
                notes.push(format!("UTF-8 TOML, at most {LONGEST} bytes"));
            }
        }
        let more = constraints(op.map_or(command.get_name(), |op| op.id), id);
        if !more.is_empty() {
            notes.push(more.into());
        }
        lines.push(format!("- `{}` ({}): {}.", names.join("`, `"), notes.join("; "), help.trim_end_matches('.')));
    }
    lines.join("\n")
}

fn local(command: &Command) -> bool {
    command
        .get_bin_name()
        .and_then(|path| path.strip_prefix("moot "))
        .is_some_and(|path| crate::ASK_NO_SERVER.contains(&path))
}

#[test]
fn local_flags_match_the_settings_reference() {
    let mut root = crate::command();
    root.build();
    let settings = super::settings::records();
    for name in crate::ASK_NO_SERVER {
        let command = root.find_subcommand(name).unwrap();
        let flags: BTreeSet<_> = command
            .get_arguments()
            .filter_map(Arg::get_long)
            .filter(|flag| !matches!(*flag, "help" | "server"))
            .map(|flag| format!("--{flag}"))
            .collect();
        let mut documented: BTreeSet<_> = settings
            .iter()
            .filter(|row| row["cli"] != "—" && super::text(row, "commands").split([',', ' ']).any(|word| word == name))
            .map(|row| super::text(row, "cli").to_owned())
            .collect();
        if name == "serve" {
            documented.insert("--demo".into());
        }
        assert_eq!(flags, documented, "moot {name}");
    }
}

#[test]
fn only_the_local_link_command_refuses_a_server() {
    let rows = records();
    for (name, local) in [("moot sign-in-link", true), ("moot account sign-in-link", false)] {
        let row = rows.iter().find(|row| row["name"] == name).unwrap();
        assert_eq!(row["arguments"].as_str().unwrap().contains("refuses --server"), local);
        assert_eq!(row["rules"].as_str().unwrap().contains("file settings"), local);
    }
}

fn argument_help(command: &Command, arg: &Arg, first: &str) -> String {
    if arg.get_id() == "server" && local(command) {
        return "Not accepted here. This command uses local settings and refuses --server".into();
    }
    let mut help = match arg.get_long_help().or_else(|| arg.get_help()) {
        Some(help) => help.to_string(),
        // The text of the common hidden options lives on the first page, not on the Arg.
        None => {
            let flag = match arg.get_short() {
                Some(short) => format!("-{short}, {arg}"),
                None => arg.to_string(),
            };
            first
                .lines()
                .find_map(|line| line.trim().strip_prefix(&flag).map(str::trim))
                .unwrap_or_else(|| panic!("{}: no help for {arg}", command.get_name()))
                .to_owned()
        }
    };
    assert!(!help.is_empty(), "empty help for {arg}");
    if local(command) && arg.get_id() == "data" {
        // A checked-in reference must not depend on which OS produced it.
        let (text, _) = help.split_once(" [default: ").unwrap();
        help = format!("{text} [default: {}]", super::settings::DATA_DEFAULT);
    }
    help
}

/// Checks in the handlers and value parsers that clap and the input schema cannot describe.
fn constraints(command: &str, field: &str) -> &'static str {
    match (command, field) {
        ("watch", "since") => "whole event number, at least 0",
        (name, "server") if !crate::ASK_NO_SERVER.contains(&name) => "HTTP or HTTPS; before or after the command",
        ("server.set_log", "slow") => "positive whole milliseconds (ms), seconds (s) or off",
        ("server.set_log", "for") => "1m to 24h, whole minutes or hours; requires a level or `--slow`",
        ("serve" | "config", "log_file") => "default: stderr",
        ("serve" | "config", "url") => "default: from the request",
        ("setup-link" | "sign-in-link", "url") => "default: from `--addr`",
        ("login" | "logout", "address") => "HTTP or HTTPS, optionally followed by the workspace address",
        ("webhook.create", "url") => "HTTP or HTTPS, at most 2000 characters",
        ("message.search", "from" | "to") => "UTC date, days (d) or hours (h) ago, or Unix milliseconds",
        (_, "query") => "1 to 200 characters, including a letter or digit",
        (_, "text") => "up to 8000 characters; empty only with files",
        (_, "emoji") => "1 to 32 bytes, not just ASCII, no spaces or control characters",
        (_, "nonce") => "1 to 64 printable ASCII characters",
        (_, "file_ids") => "repeat `--files` or separate ids with commas; use `./12` for a file named 12",
        (_, "avatar_id") => "digits mean an id; use `./12` for a file named 12",
        (_, "manage_days") => "only with `--may manage`",
        (_, "topic") => "up to 300 characters",
        (_, "status") => "up to 80 characters",
        ("file.upload", "name") => "the stored name is cut to 200 characters",
        ("channel.create" | "channel.update", "name") => {
            "1 to 80 letters, digits, dashes or underscores; start with a letter or digit and include a letter"
        }
        (_, "name") => "1 to 80 characters",
        (_, "handle") => {
            "1 to 32 letters (a–z), digits, dots, dashes or underscores; start with a letter and end with a letter or digit"
        }
        ("workspace.create", "address") => "start with a letter and do not end with a dash; server paths are reserved",
        (_, "channel") => "channel name, `#name` or id",
        (_, "user" | "author" | "users") => "handle, `@handle` or id",
        (_, "since" | "before" | "after" | "around") => "whole number",
        (_, "question") => "use the question from the earlier answer to the same command",
        (_, id) if command.contains('.') && id.ends_with("_id") => "whole id above 0 and below 2^53",
        _ => "",
    }
}

fn rules(command: &Command, details: &str, op: Option<&Op>) -> String {
    let mut lines = Vec::new();
    if !details.is_empty() {
        lines.push(details.to_owned());
    }
    if let Some(op) = op {
        if op.scope == Scope::Workspace {
            lines.push("Use a workspace address and its token.".into());
        }
        if op.asks_for_sure() {
            lines.push("When confirmation is needed, `--sure` skips the prompt. With `--json` or without a terminal, moot never prompts.".into());
        }
    }
    if local(command) {
        lines.push("For ordinary settings, options override variables, then file settings, then defaults. `--data` without `--config` skips the file, not inherited storage settings such as `MOOT_DATABASE=postgres`.".into());
    }
    let id = op.map_or(command.get_name(), |op| op.id);
    if matches!(id, "serve" | "server.set_log") {
        lines.push(format!(
            "Separate log levels with commas. Use `part=level` for a part: {}.",
            moot_server::log::PARTS.join(", ")
        ));
    }
    if id == "server.info" {
        lines.push(format!("Without `--server` or saved logins, ask `{}`.", crate::cli::HERE));
    }
    let extra = match id {
        "help" => "Give a command path without the initial `moot`. With no path this prints the first page.",
        "serve" => {
            "Set all four login provider settings or none. `--log-size` applies only with a log file. Remove first-start flags and variables before restarting. `--demo` uses no settings file, data folder or log file. It rejects `--config`, storage, first-start and login provider flags and ignores their environment variables."
        }
        "config" => {
            "The output shows ordinary values and sources, including storage settings and secret-file paths. `# Required environment: NAME, NAME` lists variables still needed for secrets, never their contents."
        }
        "setup-link" | "sign-in-link" => "Link commands ignore first-start variables and need no upload credentials.",
        "channel.remove_member" => "When removing yourself, only a private channel asks for confirmation.",
        "token.create" => "With `--user` for a bot, `--may` must be `read` or `write`.",
        "login" | "logout" => "If you give both the address and `--server`, they must agree.",
        "watch" => "Use a workspace address. Events are always JSON; `--json` also prints errors as JSON.",
        "invite.show" | "invite.join" => "The link chooses the server. `--server` must match it.",
        "message.send" => "Give text, `--files`, or both.",
        "message.list" => "`--before`, `--after` and `--around` conflict with one another.",
        "user.update" => "`--avatar` conflicts with `--remove-avatar`. Only bots can change their handle here.",
        "file.upload" => {
            "With `--content`, the name is not a path. Give `--width` and `--height` together for picture dimensions."
        }
        "file.download" => {
            "With `--inline` and no path nothing is saved. The path `-` writes only the bytes, even with `--json`."
        }
        "webhook.create" => {
            "Incoming requires `--name` and `--channel` and forbids `--url`. Outgoing requires `--url` and forbids `--channel`."
        }
        _ if command.is_subcommand_required_set() => {
            "Choose a command. Add `--help` after it for its arguments and examples."
        }
        _ => "",
    };
    if !extra.is_empty() {
        lines.push(extra.into());
    }
    lines.join(" ")
}
