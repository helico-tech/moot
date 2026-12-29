//! Server transactions behind workspace operations. No workspace database is open here.
use crate::identity::{self, SignedIn};
use crate::input::invalid;
use crate::store::{self, Actor, Out, Transaction};
use crate::text;
use moot_api::{Account, ApiError, CreateWorkspace, ErrorCode, List, ServerWorkspace, Time};
use url::Url;

/// How many can be open. Each holds about 12 files open, and a service of Homebrew gets 256.
// shortcut: 10, upgrade with M6-03, which raises the number of files
const MOST: u32 = 10;

pub fn details(input: &CreateWorkspace) -> Result<(String, String), ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let address = text::address(&input.address).map_err(|e| e.at("address"))?;
    Ok((name, address))
}

pub fn still_admin(tx: &Transaction, me: &SignedIn, now: Time) -> store::Result<Account> {
    identity::still_there(tx, me, now)?;
    let account = store::account(tx, me.id)?;
    if account.server_admin { Ok(account) } else { Err(admins_only().into()) }
}

pub fn admins_only() -> ApiError {
    ApiError::new(ErrorCode::Forbidden, "Only a server admin can do this.")
}

/// Whether there can be one more.
pub fn room(tx: &Transaction) -> store::Result<()> {
    if store::open_workspaces(tx)? >= MOST {
        let text = format!("There are already {MOST} workspaces. Delete one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

/// The one at this address, deleted or not.
pub fn there(tx: &Transaction, address: &str, soonest: Time) -> store::Result<ServerWorkspace> {
    let none = || ApiError::new(ErrorCode::NotFound, "There is no workspace at this address.").at("address");
    let address = address.trim().trim_matches('/').to_lowercase();
    Ok(store::workspace_at(tx, &address, soonest)?.ok_or_else(none)?)
}

pub fn delete(
    tx: &Transaction,
    out: &mut Out,
    me: &SignedIn,
    actor: Actor,
    address: &str,
    now: Time,
    soonest: Time,
) -> store::Result<(ServerWorkspace, bool)> {
    let by = still_admin(tx, me, now)?;
    let one = there(tx, address, soonest)?;
    if one.deleted_at.is_some() {
        return Ok((one, false));
    }
    store::delete_workspace(tx, one.id, by.id, now)?;
    out.note(actor.on("workspace", one.id));
    Ok((there(tx, &one.address, soonest)?, true))
}

/// Workspaces as a list, in the order of their names.
pub fn by_name<T>(mut items: Vec<T>, name: impl Fn(&T) -> (&String, i64)) -> List<T> {
    const LIMIT: u32 = 1000;
    items.sort_by_cached_key(|one| {
        let (name, id) = name(one);
        (name.to_lowercase(), id)
    });
    let truncated = items.len() > LIMIT as usize;
    items.truncate(LIMIT as usize);
    List { count: items.len() as u32, limit: LIMIT, truncated, next_cursor: None, items }
}

/// An invite link of this server. No error has the secret in it.
pub fn invite_link(address: Option<&str>, host: Option<&str>, link: &str) -> Result<(Url, String, String), ApiError> {
    let wrong = |text: String| invalid(text).at("url");
    let not_one =
        || wrong("This is no invite link. One looks like https://chat.example.com/harbour-bikes/invite#…".into());
    let url =
        Url::parse(link.trim()).ok().filter(|url| matches!(url.scheme(), "http" | "https")).ok_or_else(not_one)?;
    // Host and port: TLS may end at a proxy in front.
    let place = |url: &Url| url.host_str().map(|host| url.port().map_or(host.into(), |port| format!("{host}:{port}")));
    let here = address.and_then(|url| place(&Url::parse(url).ok()?));
    if ![here.as_deref(), host].iter().flatten().any(|one| Some(one.to_ascii_lowercase()) == place(&url)) {
        return Err(wrong(format!("This link is for another server: {}.", url.origin().ascii_serialization())));
    }
    let workspace = url.path().strip_prefix('/').and_then(|path| path.strip_suffix("/invite"));
    let secret = url.fragment().filter(|secret| !secret.is_empty());
    let (workspace, secret) = workspace.filter(|one| !one.is_empty()).zip(secret).ok_or_else(not_one)?;
    let (workspace, secret) = (workspace.to_string(), secret.to_string());
    Ok((url, workspace, secret))
}
