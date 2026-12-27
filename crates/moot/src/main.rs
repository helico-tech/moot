//! The `moot` binary: `serve`, and the CLI made from the operation table.

mod args;
mod background;
mod cli;
mod links;
mod login;
mod project;
mod serve;
mod show;
mod time;
mod watch;

use std::process::ExitCode;

use clap::Command;

fn command() -> Command {
    let root = Command::new("moot")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Team chat a small team hosts for itself")
        .subcommand_required(true)
        .arg_required_else_help(true);
    // The operations first: clap then sees when a command made by hand has the name of a noun.
    let root = cli::add_operations(root);
    root.subcommand(serve::command().display_order(0))
        .subcommands((1..).zip(background::commands()).map(|(place, command)| command.display_order(place)))
        .subcommand(links::setup_command().display_order(8))
        .subcommand(links::sign_in_command().display_order(9))
        .subcommand(login::command().display_order(7))
        .subcommand(watch::command().display_order(0))
}

fn main() -> ExitCode {
    let args = match command().try_get_matches() {
        Ok(args) => args,
        Err(e) => return cli::usage(&e),
    };
    match args.subcommand() {
        Some(("serve", args)) => match serve::run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => failure.print(false),
        },
        Some(("setup-link", args)) => links::setup(args),
        Some(("sign-in-link", args)) => links::sign_in(args),
        Some(("login", args)) => login::run(args),
        Some(("watch", args)) => watch::run(args),
        Some((name, args)) => background::run(name, args).unwrap_or_else(|| cli::run(name, args)),
        None => ExitCode::SUCCESS,
    }
}
