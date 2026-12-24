//! The `moot` binary: `serve`, and the CLI made from the operation table.

use clap::Command;

fn main() {
    Command::new("moot")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Team chat a small team hosts for itself")
        .arg_required_else_help(true)
        .get_matches();
}
