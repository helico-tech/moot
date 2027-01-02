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
use crate::serve;

pub fn setup_command() -> Command {
    let command =
        Command::new("setup-link").about("Create the link that sets up a new server").args(options_of_a_link());
    let details = "Run on the server's machine with the same database and URL as the service. This does not initialize \
                   storage. Earlier links stop working.";
    help::page(command, details, &["moot setup-link --url https://chat.example.com"], false)
}

pub fn sign_in_command() -> Command {
    let handle = Arg::new("handle").value_name("handle").required(true).help("Whom it signs in");
    let command = Command::new("sign-in-link").about("Create a link that signs somebody in, once");
    let details = "Run on the server's machine with the same database and URL as the service. This does not initialize \
                   storage. The link works for an hour, and the one before stops working.";
    let command = command.arg(handle).args(options_of_a_link());
    help::page(command, details, &["moot sign-in-link daan --url https://chat.example.com"], false)
}

/// The link goes to stdout, on a line of its own.
pub fn setup(args: &ArgMatches) -> ExitCode {
    print(make(args, async |accounts, home, now| {
        let token = new_setup_token(accounts, now, true).await.map_err(failed)?;
        token
            .map(|token| setup_url(home, &token))
            .ok_or_else(|| Failure::here(ErrorCode::Conflict, "moot is already set up."))
    }))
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
    print(make(args, link))
}

/// Works beside a running server: a new link changes nothing that a stream tells of.
fn make(
    args: &ArgMatches,
    link: impl AsyncFnOnce(&Arc<Store>, &str, Time) -> Result<String, Failure>,
) -> Result<String, Failure> {
    let found = config::look(args, For::Link)?;
    let settings = Settings::default();
    let runtime = runtime::Builder::new_current_thread().enable_all().build().map_err(|e| failed(e.into()))?;
    let accounts = match found.database {
        Some((db, _)) => runtime.block_on(db.beside(settings.clock.clone())).map_err(failed)?,
        None => folder::beside(&found.data, &settings).map_err(failed)?.ok_or_else(|| {
            let text =
                format!("There is no moot in {}. Is the server using another one? Pass --data.", found.data.display());
            Failure::here(ErrorCode::NotFound, text)
        })?,
    };
    let home = serve::home(found.config.url.as_ref().map(|url| url.0.as_str()), &found.config.addr.0);
    runtime.block_on(link(&accounts, &home, settings.clock.now()))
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
