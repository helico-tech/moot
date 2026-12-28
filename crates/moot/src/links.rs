//! Links that whoever runs the server makes on its command line: `moot setup-link` and `moot sign-in-link`.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Arg, ArgMatches, Command};
use moot_api::{ErrorCode, Time};
use moot_server::store::{self, Store};
use moot_server::{Settings, auth, folder};
use tokio::runtime;

use crate::cli::Failure;
use crate::config::{self, For, options_of_a_link};
use crate::help;
use crate::project::Where;

pub fn setup_command() -> Command {
    let command =
        Command::new("setup-link").about("Create the link that sets up a new server").args(options_of_a_link());
    let details = "For whoever runs the server, on its own machine. Earlier links stop working.";
    help::page(command, details, &["moot setup-link --url https://chat.example.com"], false)
}

pub fn sign_in_command() -> Command {
    let handle = Arg::new("handle").value_name("handle").required(true).help("Whom it signs in");
    let command = Command::new("sign-in-link").about("Create a link that signs somebody in, once");
    let details =
        "For whoever runs the server, on its own machine. It works for an hour, and the one before stops working.";
    let command = command.arg(handle).args(options_of_a_link());
    help::page(command, details, &["moot sign-in-link tom --url https://chat.example.com"], false)
}

/// The link goes to stdout, on a line of its own.
pub fn setup(args: &ArgMatches) -> ExitCode {
    let done = || Failure::here(ErrorCode::Conflict, "moot is already set up.");
    print(config::look(args, For::Link).and_then(|found| new_setup_link(&found.place)?.ok_or_else(done)))
}

/// `None` when there is nothing to set up.
pub fn new_setup_link(place: &Where) -> Result<Option<String>, Failure> {
    make(place, async |accounts, home, now| {
        let token = new_setup_token(accounts, now, true).await.map_err(failed)?;
        Ok(token.map(|token| setup_url(home, &token)))
    })
}

pub fn sign_in(args: &ArgMatches) -> ExitCode {
    let link = async |accounts: &Arc<Store>, home: &str, now| {
        let typed = args.get_one::<String>("handle").map_or("", |typed| typed.trim());
        let handle = typed.strip_prefix('@').unwrap_or(typed).to_lowercase();
        let nobody = Failure::here(ErrorCode::NotFound, format!("There is nobody called @{handle} on this server."));
        let token = auth::secret().map_err(|e| failed(e.into()))?;
        let hash = auth::hash(&token);
        let made = accounts.write(move |tx, out| match store::account_with(tx, &handle)? {
            Some(id) => {
                out.command_link(Some(id));
                store::add_sign_in_link(tx, id, None, false, &hash, now).map(Some)
            }
            None => Ok(None),
        });
        made.await.map_err(failed)?.ok_or(nobody)?;
        Ok(format!("{home}/link#{token}"))
    };
    print(config::look(args, For::Link).and_then(|found| make(&found.place, link)))
}

/// Works beside a running server: a new link changes nothing that a stream tells of.
fn make<T>(place: &Where, link: impl AsyncFnOnce(&Arc<Store>, &str, Time) -> Result<T, Failure>) -> Result<T, Failure> {
    let (accounts, now) = open(place)?;
    // Before the link: the one before stops working by it.
    let home = place.home()?;
    let runtime = runtime::Builder::new_current_thread().build().map_err(|e| failed(e.into()))?;
    runtime.block_on(link(&accounts, &home, now))
}

fn print(link: Result<String, Failure>) -> ExitCode {
    match link {
        Ok(link) => {
            let _ = writeln!(std::io::stdout(), "{link}");
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(false),
    }
}

/// The accounts of the server in the data folder, and the time.
fn open(place: &Where) -> Result<(Arc<Store>, Time), Failure> {
    let settings = Settings::default();
    let none = || {
        let text = match &place.project {
            Some(_) => "The moot of this project was never started. Run moot start.".into(),
            None => {
                format!("There is no moot in {}. Is the server using another one? Pass --data.", place.data.display())
            }
        };
        Failure::here(ErrorCode::NotFound, text)
    };
    let accounts = folder::beside(&place.data, &settings).map_err(|e| match e {
        store::Error::Older if place.project.is_some() => {
            Failure::here(ErrorCode::Internal, "This data is from an older moot. moot stop, then moot start.")
        }
        e => failed(e),
    });
    let accounts = accounts?.ok_or_else(none)?;
    Ok((accounts, settings.clock.now()))
}

fn failed(e: store::Error) -> Failure {
    Failure::here(ErrorCode::Internal, e.to_string())
}

/// Makes the one setup link that works. `None` when somebody has an account: then there is nothing to set up.
pub async fn new_setup_token(accounts: &Arc<Store>, now: Time, command: bool) -> store::Result<Option<String>> {
    let token = auth::secret()?;
    let hash = auth::hash(&token);
    let made = accounts.write(move |tx, out| {
        let needed = !store::has_accounts(tx)?;
        if needed {
            store::add_setup_link(tx, &hash, now)?;
            if command {
                out.command_link(None);
            }
        }
        Ok(needed)
    });
    Ok(made.await?.then_some(token))
}

/// The token stands behind `#`: a browser sends it to nobody.
pub fn setup_url(home: &str, token: &str) -> String {
    format!("{home}/setup#{token}")
}
