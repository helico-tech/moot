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
use crate::serve::{folder, home, where_it_is};

pub fn setup_command() -> Command {
    Command::new("setup-link")
        .about("Makes a new link to set moot up with. Earlier ones stop working")
        .args(where_it_is())
}

pub fn sign_in_command() -> Command {
    let handle = Arg::new("handle").required(true).help("Whom it signs in");
    Command::new("sign-in-link")
        .about("Makes a link that signs somebody in, once, within an hour. The one before stops working")
        .arg(handle)
        .args(where_it_is())
}

/// The link goes to stdout, on a line of its own.
pub fn setup(args: &ArgMatches) -> ExitCode {
    run(args, async |accounts, now| {
        let token = new_setup_token(accounts, now).await.map_err(failed)?;
        let token = token.ok_or_else(|| Failure::here(ErrorCode::Conflict, "moot is already set up."))?;
        Ok(setup_url(&address(args), &token))
    })
}

pub fn sign_in(args: &ArgMatches) -> ExitCode {
    run(args, async |accounts, now| {
        let typed = args.get_one::<String>("handle").map_or("", |typed| typed.trim());
        let handle = typed.strip_prefix('@').unwrap_or(typed).to_lowercase();
        let nobody = Failure::here(ErrorCode::NotFound, format!("There is nobody called @{handle} on this server."));
        let token = auth::secret().map_err(|e| failed(e.into()))?;
        let hash = auth::hash(&token);
        let made = accounts.write(move |tx, _| match store::account_with(tx, &handle)? {
            Some(id) => store::add_sign_in_link(tx, id, None, &hash, now).map(Some),
            None => Ok(None),
        });
        made.await.map_err(failed)?.ok_or(nobody)?;
        Ok(format!("{}/link#{token}", address(args)))
    })
}

/// Works beside a running server: a new link changes nothing that a stream tells of.
fn run(args: &ArgMatches, make: impl AsyncFnOnce(&Arc<Store>, Time) -> Result<String, Failure>) -> ExitCode {
    let link = open(args).and_then(|(accounts, now)| {
        let runtime = runtime::Builder::new_current_thread().build().map_err(|e| failed(e.into()))?;
        runtime.block_on(make(&accounts, now))
    });
    match link {
        Ok(link) => {
            let _ = writeln!(std::io::stdout(), "{link}");
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(false),
    }
}

/// The accounts of the server in the data folder, and the time.
fn open(args: &ArgMatches) -> Result<(Arc<Store>, Time), Failure> {
    let data = folder(args).map_err(|e| failed(store::Error::Other(e)))?;
    let settings = Settings::default();
    let none = || {
        let text = format!("There is no moot in {}. Is the server using another one? Pass --data.", data.display());
        Failure::here(ErrorCode::NotFound, text)
    };
    let accounts = folder::beside(&data, &settings).map_err(failed)?.ok_or_else(none)?;
    Ok((accounts, settings.clock.now()))
}

fn failed(e: store::Error) -> Failure {
    Failure::here(ErrorCode::Internal, e.to_string())
}

/// Where people open moot, as far as this command knows.
fn address(args: &ArgMatches) -> String {
    let addr = args.get_one::<String>("addr").map_or("", String::as_str);
    home(args.get_one::<String>("url").map(String::as_str), addr)
}

/// Makes the one setup link that works. `None` when somebody has an account: then there is nothing to set up.
pub async fn new_setup_token(accounts: &Arc<Store>, now: Time) -> store::Result<Option<String>> {
    let token = auth::secret()?;
    let hash = auth::hash(&token);
    let made = accounts.write(move |tx, _| {
        let needed = !store::has_accounts(tx)?;
        if needed {
            store::add_setup_link(tx, &hash, now)?;
        }
        Ok(needed)
    });
    Ok(made.await?.then_some(token))
}

/// The token stands behind `#`: a browser sends it to nobody.
pub fn setup_url(home: &str, token: &str) -> String {
    format!("{home}/setup#{token}")
}
