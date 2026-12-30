//! Server transactions behind account and workspace operations. No workspace database is open here.
use crate::credentials::with_handle;
use crate::identity::{self, SignedIn};
use crate::input::{Page, invalid};
use crate::preview::Asked;
use crate::store::{self, Actor, Out, Transaction};
use crate::{text, time};
use moot_api::{
    Account, ApiError, CreateWorkspace, DeleteWorkspace, ErrorCode, List, ListAccounts, ServerAccount, ServerWorkspace,
    SetServerAdmin, Time, UpdateAccount,
};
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

pub fn list_accounts(
    tx: &Transaction,
    me: &SignedIn,
    input: ListAccounts,
    now: Time,
) -> store::Result<List<ServerAccount>> {
    still_admin(tx, me, now)?;
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let all = store::all_accounts(tx, page.after, page.most())?;
    Ok(page.list(all, |one| one.id))
}

pub fn requested_handle(input: UpdateAccount) -> Result<String, ApiError> {
    text::handle(&input.handle).map_err(|e| e.at("handle"))
}

/// How many handles are kept for one account. Else somebody takes many, and nobody else can have them.
const MOST_OLD_HANDLES: usize = 5;

/// The caller holds the cross-workspace turn from the bot check until the handle has been copied.
pub fn update_account(
    tx: &Transaction,
    me: &SignedIn,
    handle: &str,
    of_a_bot: bool,
    now: Time,
) -> store::Result<Account> {
    identity::still_there(tx, me, now)?;
    let account = store::account(tx, me.id)?;
    if account.handle == handle {
        return Ok(account);
    }
    if of_a_bot || !store::handle_is_free(tx, handle, Some(me.id), now)? {
        return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
    }
    let old = store::old_handles(tx, me.id, now)?;
    let is_back = old.iter().any(|(old, _)| old == handle);
    if let Some((_, until)) = old.first().filter(|_| old.len() >= MOST_OLD_HANDLES && !is_back) {
        let day = time::day(*until, now);
        let text = format!("You changed your handle 5 times this month. Take an old one back, or wait until {day}.");
        return Err(ApiError::new(ErrorCode::Conflict, text).at("handle").into());
    }
    store::change_handle(tx, me.id, handle, now)?;
    store::account(tx, me.id)
}

/// Check the current administrator and the account that would change.
fn who_becomes_admin(tx: &Transaction, me: &SignedIn, input: &SetServerAdmin, now: Time) -> store::Result<Account> {
    still_admin(tx, me, now)?;
    let account = store::account(tx, with_handle(tx, &input.account)?)?;
    if account.server_admin && !input.server_admin && store::is_last_server_admin(tx, account.id)? {
        return Err(ApiError::new(ErrorCode::Conflict, "Make someone else a server admin first.").into());
    }
    Ok(account)
}

pub fn set_admin(
    tx: &Transaction,
    out: &mut Out,
    me: &SignedIn,
    input: SetServerAdmin,
    target_id: Option<i64>,
    actor: Actor,
    now: Time,
) -> store::Result<Account> {
    let server_admin = input.server_admin;
    let before = who_becomes_admin(tx, me, &input, now)?;
    if target_id.is_some_and(|id| id != before.id) {
        return Err(crate::preview::replaced().into());
    }
    if before.server_admin == server_admin {
        return Ok(before);
    }
    if !server_admin {
        // They may have made one for anybody, and could come back with it.
        store::remove_sign_in_links(tx)?;
    }
    store::set_server_admin(tx, before.id, server_admin)?;
    // What may manage does another thing from now on than what its person said yes to.
    store::forget_account_manage(tx, before.id)?;
    let role = if server_admin { "server_admin" } else { "account" };
    out.note(actor.on("account", before.id).of(before.id).role(role));
    store::account(tx, before.id)
}

pub fn ask_set_admin(tx: &Transaction, me: &SignedIn, input: SetServerAdmin, now: Time) -> store::Result<Asked> {
    let of = who_becomes_admin(tx, me, &input, now)?;
    let input = SetServerAdmin { account: of.handle.clone(), ..input };
    if of.server_admin == input.server_admin {
        let id = of.id;
        return Ok(Asked::already(input, of)?.target(id));
    }
    let what = if input.server_admin { "a server admin from now on" } else { "no server admin any more" };
    let line = format!("@{}, {}: {what}", of.handle, text::quoted(&of.name));
    // The web app says the same in its dialogs: `the_web_app_says_the_same`.
    let means = if input.server_admin {
        "Server admins make and delete workspaces, and make sign-in links. With such a link one can sign in as \
         anybody here."
    } else {
        "Every sign-in link that nobody has used yet stops working. Make new ones."
    };
    Ok(Asked::new(input, Some(vec![line, means.into()]))?.target(of.id))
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
    (address, target_id): (&str, Option<i64>),
    now: Time,
    soonest: Time,
) -> store::Result<(ServerWorkspace, bool)> {
    let by = still_admin(tx, me, now)?;
    let one = there(tx, address, soonest)?;
    if target_id.is_some_and(|id| id != one.id) {
        return Err(crate::questions::over().into());
    }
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

pub fn ask_delete(
    tx: &Transaction,
    me: &SignedIn,
    input: DeleteWorkspace,
    now: Time,
    soonest: Time,
) -> store::Result<Asked> {
    const BACK: &str = "For 14 days a server admin can restore it.";
    still_admin(tx, me, now)?;
    let one = there(tx, &input.address, soonest)?;
    let input = DeleteWorkspace { address: one.address.clone(), ..input };
    if one.deleted_at.is_some() {
        let id = one.id;
        return Ok(Asked::already(input, one)?.target(id));
    }
    let people = match one.people_count {
        1 => "1 person".into(),
        count => format!("{} people", crate::preview::thousands(count)),
    };
    let what = format!("/{}, {}", one.address, text::quoted(&one.name));
    // Another one can have the address by then. Somebody more in it changes nothing.
    Ok(Asked::new(input, Some(vec![format!("{what}, {people}"), BACK.into()]))?.fixed(vec![what]).target(one.id))
}
