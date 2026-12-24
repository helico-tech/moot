//! The `moot` binary: `serve`, and the CLI made from the operation table.

mod serve;

use std::process::ExitCode;

use clap::Command;

fn main() -> ExitCode {
    let args = Command::new("moot")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Team chat a small team hosts for itself")
        .arg_required_else_help(true)
        .subcommand(serve::command())
        .get_matches();
    let done = match args.subcommand() {
        Some(("serve", args)) => serve::run(args),
        _ => Ok(()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            moot_server::log(why);
            ExitCode::FAILURE
        }
    }
}
