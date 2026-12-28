//! The `moot` binary: `serve`, and the CLI made from the operation table.

mod args;
mod background;
mod cli;
mod config;
mod files;
mod help;
mod links;
mod login;
mod project;
mod serve;
mod show;
mod watch;
mod whoami;

use std::process::ExitCode;

use clap::Command;
use moot_api::ErrorCode;

use crate::cli::Failure;

fn command() -> Command {
    let root =
        Command::new("moot").version(env!("CARGO_PKG_VERSION")).subcommand_required(true).arg_required_else_help(true);
    // The operations first: clap then sees when a command made by hand has the name of a noun.
    let root = cli::add_operations(root)
        .subcommand(serve::command())
        .subcommand(config::command())
        .subcommands(background::commands())
        .subcommand(links::setup_command())
        .subcommand(links::sign_in_command())
        .subcommand(login::command())
        .subcommand(login::logout_command())
        .subcommand(whoami::command())
        .subcommand(watch::command());
    let page = help::first_page(&root);
    root.override_help(page)
}

/// The commands about a process or a folder on this machine. They ask no server, so nobody can say which one.
const ASK_NO_SERVER: [&str; 9] =
    ["serve", "config", "setup-link", "sign-in-link", "init", "start", "stop", "status", "logs"];

fn main() -> ExitCode {
    let args = match command().try_get_matches() {
        Ok(args) => args,
        Err(e) => return cli::usage(&e),
    };
    let Some((name, args)) = args.subcommand() else { return ExitCode::SUCCESS };
    // Else `moot stop --server` would stop another one than was said.
    if ASK_NO_SERVER.contains(&name) && args.value_source("server").is_some() {
        let text = format!("moot {name} asks no server. Leave out --server.");
        return Failure::here(ErrorCode::Invalid, text).print(false);
    }
    match name {
        "serve" => match serve::run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => failure.print(false),
        },
        "config" => config::run(args),
        "setup-link" => links::setup(args),
        "sign-in-link" => links::sign_in(args),
        "login" => login::run(args, login::login),
        "logout" => login::run(args, login::logout),
        "whoami" => whoami::run(args),
        "watch" => watch::run(args),
        _ => background::run(name, args).unwrap_or_else(|| cli::run(name, args)),
    }
}
