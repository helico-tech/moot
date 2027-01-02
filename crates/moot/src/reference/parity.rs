//! Compare the generated records with what clap, the resolver and `moot config` actually accept or show.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::error::ErrorKind;
use clap::{ArgMatches, Command};
use moot_server::settings::{self, ALL, ENV_ONLY, Lines, Setting, Source, Sources};
use serde_json::Value;

use super::{commands, text};
use crate::ASK_NO_SERVER;
use crate::config::ENDPOINTS;

fn indexed(rows: Vec<Value>) -> BTreeMap<String, Value> {
    let mut by_name = BTreeMap::new();
    for row in rows {
        let name = text(&row, "name").to_owned();
        assert!(by_name.insert(name.clone(), row).is_none(), "duplicate {name}");
    }
    by_name
}

#[test]
fn file_settings_match_the_resolver_and_config_output() {
    let rows = indexed(super::settings::records());
    let file: Vec<_> = rows.values().filter(|row| row["toml"] != "—").collect();
    let examples = file.iter().map(|row| text(row, "example")).collect::<Vec<_>>().join("\n");
    let parsed = settings::parse(examples.as_bytes()).unwrap();
    assert_eq!(file.len(), ALL.len());
    assert_eq!(parsed.len(), ALL.len());

    let from = Sources {
        typed: &|_| None,
        env: &|_| None,
        wants: &|_| true,
        whole: &|path, _| Ok(path.into()),
        open: &|path, _| {
            let secret = if path == parsed["azure_sas_token"].0.as_str() {
                "sv=2023-11-03&sp=rcwdl&st=2025-01-01T00%3A00%3A00Z&se=2099-01-01T00%3A00%3A00Z\
                 &spr=https&sr=c&sig=not-a-real-signature%3D"
            } else {
                "not-a-real-secret"
            };
            Ok(Some(secret.into()))
        },
    };
    let (_, shown) = settings::choose(&parsed, &from).unwrap();
    let page = settings::print(&shown, Path::new("/data"));
    assert!(!page.contains("not-a-real-secret") && !page.contains("not-a-real-signature"));
    let printed = settings::parse(page.as_bytes()).unwrap();
    assert_eq!(printed.len(), ALL.len());
    let (_, defaults) = settings::choose(&Lines::new(), &from).unwrap();
    for setting in ALL {
        let key = setting.key();
        let row = &rows[&key];
        assert_eq!(row["toml"], key);
        assert_eq!(row["cli"], format!("--{}", setting.option()));
        assert_eq!(row["purpose"], format!("{}.", setting.help));
        assert!(text(row, "values").starts_with(setting.values()), "{key}");
        assert!(text(row, "rules").contains(setting.rules()), "{key}");
        assert_eq!(parsed[setting.name].0, setting.example, "{key}");
        assert_eq!(printed[setting.name].0, setting.example, "{key}");
        assert_eq!(defaults[setting.name], (setting.default.into(), Source::Default), "{key}");
        let default = text(row, "default");
        match (setting.name, setting.default) {
            ("data", "") => assert!(default.contains("on macOS") && default.contains("on Linux")),
            ("url", "") => assert!(default.contains("request") && default.contains("addr")),
            ("metrics", "") => assert_eq!(default, "Off"),
            ("log_file", "") => assert_eq!(default, "stderr"),
            (_, "") => assert_eq!(default, "Not set", "{key}"),
            (_, value) => assert_eq!(default, value, "{key}"),
        }
        if setting.secret {
            assert!(settings::parse(format!("{} = \"not-a-real-secret\"", setting.name).as_bytes()).is_err());
        }
    }
}

#[test]
fn every_environment_name_is_registered_and_read() {
    let rows = indexed(super::settings::records());
    assert_eq!(
        rows["azure_sas_token_file"]["env"],
        "MOOT_AZURE_SAS_TOKEN_FILE, MOOT_AZURE_SAS_TOKEN, AZURE_STORAGE_SAS_TOKEN"
    );
    let mut registered: BTreeSet<_> = settings::variables().collect();
    for setting in ALL {
        let mut names: Vec<_> = setting.variables().collect();
        if let Some(alias) = setting.alias() {
            assert!(registered.insert(alias.into()), "duplicate {alias}");
            names.push(alias.into());
        }
        assert_eq!(rows[&setting.key()]["env"], names.join(", "), "{}", setting.name);
    }
    // Observe the actual lookups. Provider aliases are consulted only when their backend wins.
    let looked_up = RefCell::new(BTreeSet::new());
    let uploads = ALL.iter().find(|setting| setting.name == "uploads").unwrap();
    let selector = uploads.variable();
    for backend in uploads.form.split('|') {
        let from = Sources {
            typed: &|_| None,
            env: &|name| {
                looked_up.borrow_mut().insert(name.to_owned());
                (name == selector).then(|| backend.into())
            },
            wants: &|_| true,
            whole: &|_, _| unreachable!(),
            open: &|_, _| unreachable!(),
        };
        settings::choose(&Lines::new(), &from).unwrap();
    }
    let mut read = looked_up.into_inner();
    for control in ENV_ONLY {
        assert!(read.insert(control.variable()));
        assert_eq!(rows[control.name]["env"], control.variable());
    }
    assert_eq!(read, registered);
    assert!(registered.insert("MOOT_CONFIG".into()));
    for &(_, endpoints) in ENDPOINTS {
        for &name in endpoints {
            assert!(registered.insert(name.into()));
            assert_eq!(rows[name]["env"], name);
            assert_eq!(rows[name]["values"], "Must be unset");
        }
    }
    let mut documented = BTreeSet::new();
    for row in rows.values().filter(|row| row["commands"] != "Tests only") {
        for name in text(row, "env").split(", ") {
            if ["MOOT_", "AWS_", "AZURE_"].into_iter().any(|prefix| name.starts_with(prefix)) {
                assert!(documented.insert(name.to_owned()), "duplicate {name}");
            }
        }
    }
    assert_eq!(documented, registered);
}

fn parse(command: &Command, args: &[&str]) -> Result<ArgMatches, clap::Error> {
    let name = command.get_name();
    let handle = (name == "sign-in-link").then_some("daan");
    command.clone().try_get_matches_from([name].into_iter().chain(handle).chain(args.iter().copied()))
}

#[test]
fn first_start_and_file_selection_are_not_file_settings() {
    let rows = indexed(super::settings::records());
    assert_eq!(rows["config"]["env"], "MOOT_CONFIG");
    assert_eq!(rows["config"]["cli"], "--config");
    for key in ["config", "demo"].into_iter().chain(ENV_ONLY.iter().map(|s| s.name)) {
        assert!(settings::parse(format!("{key} = 1").as_bytes()).is_err(), "{key}");
    }
    for control in ENV_ONLY {
        let row = &rows[control.name];
        assert_eq!(row["cli"], format!("--{}", control.option()));
        assert_eq!(row["example"], format!("{}=1", control.variable()));
        assert_eq!(row["purpose"], format!("{}.", control.help));
        assert_eq!(row["default"], "No initialization");
        assert!(text(row, "values").contains("Flag without a value"));
    }
}

#[test]
fn local_flags_have_the_documented_scope_value_and_help() {
    let mut root = crate::command();
    root.build();
    let rows = indexed(super::settings::records());
    let cli = indexed(commands::records());
    let flags: Vec<_> = rows.values().filter(|row| row["cli"] != "—").collect();
    assert_eq!(flags.len(), ALL.len() + ENV_ONLY.len() + 1);
    for row in &flags {
        for part in text(row, "commands").split(", ") {
            let command = part.strip_suffix(" (except the demo)").unwrap_or(part);
            assert!(ASK_NO_SERVER.contains(&command), "{}: {part}", row["name"]);
        }
    }
    for name in ASK_NO_SERVER {
        let command = root.find_subcommand(name).unwrap();
        let page = parse(command, &["--help"]).unwrap_err();
        assert_eq!(page.kind(), ErrorKind::DisplayHelp);
        let page = page.to_string();
        let arguments = text(&cli[&format!("moot {name}")], "arguments");
        for setting in ALL.iter().filter(|s| s.secret) {
            let raw = format!("--{}", setting.name.replace('_', "-"));
            let error = parse(command, &[&raw, "not-a-real-secret"]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::UnknownArgument, "{name} {raw}");
        }
        for row in &flags {
            let key = text(row, "name");
            let flag = text(row, "cli");
            let setting = ALL.iter().find(|s| s.key() == key);
            let control = ENV_ONLY.iter().any(|s| s.name == key);
            let allowed = match name {
                "serve" => true,
                "config" => !control,
                _ => key == "config" || setting.is_some_and(Setting::link),
            };
            let scope = text(row, "commands");
            assert_eq!(scope.split(", ").any(|part| part.split_whitespace().next() == Some(name)), allowed, "{key}");
            let mut args = vec![flag];
            if !control {
                args.push(setting.map_or("/config.toml", |s| s.example));
            }
            let result = parse(command, &args);
            if !allowed {
                assert_eq!(result.unwrap_err().kind(), ErrorKind::UnknownArgument, "{name} {flag}");
                continue;
            }
            let found = result.unwrap();
            if control {
                assert!(found.get_flag(key));
                assert!(parse(command, &[&format!("{flag}=1")]).is_err());
            } else {
                assert_eq!(found.get_one::<String>(key).unwrap(), args[1]);
                assert!(parse(command, &[flag]).is_err());
            }
            if name == "serve" {
                let demo = setting.is_some_and(Setting::demo);
                assert_eq!(scope.contains("except the demo"), !demo, "{flag}");
                args.push("--demo");
                assert_eq!(parse(command, &args).is_ok(), demo, "{flag}");
            }
            check_help(command, &page, arguments, row, setting);
        }
    }
}

fn check_help(command: &Command, page: &str, arguments: &str, row: &Value, setting: Option<&Setting>) {
    let key = text(row, "name");
    let flag = text(row, "cli");
    let arg = command.get_arguments().find(|arg| arg.get_id() == key).unwrap();
    let (form, env) = match setting {
        Some(s) => (format!("{flag} <{}>", s.form), text(row, "env")),
        None if key == "config" => (format!("{flag} <file>"), text(row, "env")),
        None => (flag.to_owned(), text(row, "example")),
    };
    assert_eq!(arg.to_string(), form, "{}", command.get_name());
    assert!(
        arg.get_short().is_none() && arg.get_all_short_aliases().is_none() && arg.get_all_aliases().is_none(),
        "{flag} has an undocumented spelling"
    );
    let help = arg.get_help().unwrap().to_string();
    assert!(page.contains(&form) && page.contains(&help), "{form}: {help}");
    let line = arguments.lines().find(|line| line.starts_with(&format!("- `{form}` "))).unwrap();
    let env = format!("[env: {env}]");
    assert!(help.contains(&env) && line.contains(&env), "{line}");
    if let Some(setting) = setting {
        assert!(help.starts_with(setting.help) && line.contains(setting.values().trim_end_matches('.')), "{line}");
        if key == "data" {
            let path = help.split_once("[default: ").unwrap().1.trim_end_matches(']');
            assert!(text(row, "default").contains(path) && line.contains(path));
        } else if !setting.default.is_empty() {
            let default = format!("[default: {}]", text(row, "default"));
            assert!(help.contains(&default) && line.contains(&default), "{line}");
        }
    }
}

#[test]
fn command_records_cover_the_installed_tree_including_hidden_arguments() {
    let mut root = crate::command();
    // Without a normal invocation clap builds the completion tree under `help` instead.
    let help = root.try_get_matches_from_mut(["moot", "--help"]).unwrap_err();
    assert_eq!(help.kind(), ErrorKind::DisplayHelp);
    root.build();
    let mut rows = indexed(commands::records());
    let mut pending = vec![&root];
    while let Some(command) = pending.pop() {
        let name = command.get_bin_name().unwrap();
        let row = rows.remove(name).unwrap_or_else(|| panic!("missing {name}"));
        let page = command.clone().render_long_help().to_string();
        assert_eq!(page.lines().next().unwrap(), text(&row, "purpose"), "{name}");
        let usage = page.lines().find_map(|line| line.strip_prefix("Usage: ")).unwrap();
        assert_eq!(usage, text(&row, "usage"), "{name}");
        let mut lines = text(&row, "arguments").lines();
        if command.is_subcommand_required_set() {
            let choices = lines.next().unwrap().split_once("Choose one of ").unwrap().1;
            let expected =
                command.get_subcommands().flat_map(|c| [c.get_name()].into_iter().chain(c.get_all_aliases()));
            assert!(choices.split('`').skip(1).step_by(2).eq(expected), "{name}: {choices}");
        }
        let mut actual = BTreeSet::new();
        for line in lines {
            let names = line.split_once(" (").unwrap().0;
            for spelling in names.split('`').skip(1).step_by(2) {
                assert!(actual.insert(spelling.to_owned()), "{name}: duplicate {spelling}");
            }
        }
        let mut expected = BTreeSet::new();
        for arg in command.get_arguments() {
            expected.insert(arg.to_string());
            if let Some(short) = arg.get_short().filter(|_| arg.get_long().is_some()) {
                expected.insert(format!("-{short}"));
            }
            expected.extend(arg.get_all_short_aliases().into_iter().flatten().map(|a| format!("-{a}")));
            expected.extend(arg.get_all_aliases().into_iter().flatten().map(|a| format!("--{a}")));
        }
        assert_eq!(actual, expected, "{name}");
        pending.extend(command.get_subcommands());
    }
    assert!(rows.is_empty(), "orphaned commands: {:?}", rows.keys());
}
