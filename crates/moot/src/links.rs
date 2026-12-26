//! Links that whoever runs the server makes on its command line: `moot setup-link`.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{ArgMatches, Command};
use moot_api::{ErrorCode, Time};
use moot_server::store::{self, Store};
use moot_server::{Settings, auth, folder};

use crate::cli::Failure;
use crate::serve::{folder, home, where_it_is};

pub fn command() -> Command {
    Command::new("setup-link")
        .about("Makes a new link to set moot up with. Earlier ones stop working")
        .args(where_it_is())
}

/// The link goes to stdout, on a line of its own.
pub fn run(args: &ArgMatches) -> ExitCode {
    let addr = args.get_one::<String>("addr").map_or("", String::as_str);
    let home = home(args.get_one::<String>("url").map(String::as_str), addr);
    match make(args) {
        Ok(token) => {
            let _ = writeln!(std::io::stdout(), "{}", setup_url(&home, &token));
            ExitCode::SUCCESS
        }
        Err(failure) => failure.print(false),
    }
}

/// Works beside a running server: it changes nothing that a stream tells of.
fn make(args: &ArgMatches) -> Result<String, Failure> {
    let failed = |e: String| Failure::here(ErrorCode::Internal, e);
    let data = folder(args).map_err(failed)?;
    let settings = Settings::default();
    let now = settings.clock.now();
    let Some(accounts) = folder::beside(&data, &settings).map_err(|e| failed(e.to_string()))? else {
        let text = format!("There is no moot in {}. Is the server using another one? Pass --data.", data.display());
        return Err(Failure::here(ErrorCode::NotFound, text));
    };
    let runtime = tokio::runtime::Builder::new_current_thread().build().map_err(|e| failed(e.to_string()))?;
    let made = runtime.block_on(new_setup_token(&accounts, now));
    made.map_err(|e| failed(e.to_string()))?
        .ok_or_else(|| Failure::here(ErrorCode::Conflict, "moot is already set up."))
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
