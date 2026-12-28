use moot_api::{
    ApiError, ChannelKind, CreateWorkspace, DeleteWorkspace, ErrorCode, EventBody, List, Nothing, RestoreWorkspace,
    Role, ServerWorkspace, Time, UpdateWorkspace, Workspace,
};

use super::{Cx, account, channel};
use crate::auth::SignedIn;
use crate::folder::Owner;
use crate::store::{self, NewUser, Out, Sent, Transaction, Uid};
use crate::{App, Server, auth, log, push, text, time};

/// How many can be open. Each holds about 12 files open, and a service of Homebrew gets 256.
// shortcut: 10, upgrade with M6-03, which raises the number of files
const MOST: u32 = 10;

/// From the server's own database: no workspace is opened for it.
pub async fn list(server: &Server, _: &Cx, _: Nothing) -> Result<List<ServerWorkspace>, ApiError> {
    let soonest = server.soonest();
    let all = server.accounts.read(move |tx| store::all_workspaces(tx, soonest)).await?;
    Ok(account::by_name(all, |one| (&one.name, one.id)))
}

pub async fn create(server: &Server, cx: &Cx, input: CreateWorkspace) -> Result<ServerWorkspace, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let address = text::address(&input.address).map_err(|e| e.at("address"))?;
    let (me, now, held) = (cx.account()?.clone(), server.clock.now(), address.clone());
    let (whose, with) = ((me.id, me.uid), with(&me));
    let may = move |tx: &Transaction| {
        // It can have waited behind many others.
        account::still_admin(tx, &me, now)?;
        room(tx)
    };
    let app = make(server, whose, name, address, may).await?;
    let (made, by) = server.accounts.read(move |tx| Ok((there(tx, &held, now)?, store::account(tx, whose.0)?))).await?;
    log(format_args!("@{} made /{}{with}", by.handle, app.address));
    Ok(made)
}

/// Whether there can be one more.
fn room(tx: &Transaction) -> store::Result<()> {
    if store::open_workspaces(tx)? >= MOST {
        let text = format!("There are already {MOST} workspaces. Delete one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

/// The one at this address, deleted or not.
fn there(tx: &Transaction, address: &str, soonest: Time) -> store::Result<ServerWorkspace> {
    let none = || ApiError::new(ErrorCode::NotFound, "There is no workspace at this address.").at("address");
    // As one reads it somewhere: `/canal-rowing`.
    let address = address.trim().trim_matches('/').to_lowercase();
    Ok(store::workspace_at(tx, &address, soonest)?.ok_or_else(none)?)
}

/// For the log: with which token.
fn with(me: &SignedIn) -> String {
    me.token().map(|key| format!(" with token {} of the server", key.id)).unwrap_or_default()
}

/// Makes a workspace, in turn with everything else that writes a handle. It goes on when whoever asked has gone. `may`: whether
/// they still can, once it is their turn.
pub async fn make(
    server: &Server,
    (account, uid): (i64, Uid),
    name: String,
    address: String,
    may: impl FnOnce(&Transaction) -> store::Result<()> + Send + 'static,
) -> Result<App, ApiError> {
    let server = server.clone();
    auth::to_the_end(async move {
        let _turn = server.turn.clone().lock_owned().await;
        // Not before their turn: the handle can have changed since.
        let account = server.accounts.read(move |tx| store::account(tx, account)).await?;
        Ok(server.make(Owner::of(&account, uid), name, address, may).await?)
    })
    .await
}

/// It closes at once, and is there for 14 more days: contract.md, section 2, "A deleted workspace".
pub async fn delete(server: &Server, cx: &Cx, input: DeleteWorkspace) -> Result<ServerWorkspace, ApiError> {
    let (me, server, now) = (cx.account()?.clone(), server.clone(), server.clock.now());
    auth::to_the_end(async move {
        let _turn = server.turn.clone().lock_owned().await;
        let (soonest, with) = (server.soonest(), with(&me));
        let deleted = server.accounts.write(move |tx, _| {
            let by = account::still_admin(tx, &me, now)?;
            let one = there(tx, &input.address, soonest)?;
            if one.deleted_at.is_some() {
                return Ok((one, None));
            }
            store::delete_workspace(tx, one.id, by.id, now)?;
            Ok((there(tx, &one.address, soonest)?, Some(by.handle)))
        });
        let (one, by) = deleted.await?;
        let Some(by) = by else { return Ok(one) };
        server.step().await;
        server.remove(&one.address);
        let until = time::show(one.gone_at.unwrap_or(now).0);
        let day = until.split(' ').next().unwrap_or_default();
        log(format_args!("@{by} deleted /{}{with}. It can come back until {day}.", one.address));
        Ok(one)
    })
    .await
}

pub async fn restore(server: &Server, cx: &Cx, input: RestoreWorkspace) -> Result<ServerWorkspace, ApiError> {
    let (me, server) = (cx.account()?.clone(), server.clone());
    auth::to_the_end(async move {
        let address = input.address;
        let look = |me: &SignedIn| {
            let (me, address, now, soonest) = (me.clone(), address.clone(), server.clock.now(), server.soonest());
            server.accounts.read(move |tx| {
                let by = account::still_admin(tx, &me, now)?;
                let one = there(tx, &address, soonest)?;
                if one.deleted_at.is_some() {
                    room(tx)?;
                }
                Ok((one, by.handle))
            })
        };
        let (one, _) = look(&me).await?;
        if one.deleted_at.is_none() {
            return Ok(one);
        }
        // Before its turn: whoever is still at work in it may wait for theirs too.
        let is_let_go = server.let_go(one.id).await;
        let _turn = server.turn.clone().lock_owned().await;
        let (one, by) = look(&me).await?;
        if one.deleted_at.is_none() {
            return Ok(one);
        }
        if !is_let_go || !server.is_let_go(one.id) {
            let text = "This workspace is still closing. Try again.";
            return Err(ApiError::new(ErrorCode::Unavailable, text));
        }
        let (with, now, at) = (with(&me), server.clock.now(), one.address.clone());
        let restored = server.reopen(&one, move |tx| {
            // It took a while to open.
            account::still_admin(tx, &me, now)?;
            there(tx, &at, now)
        });
        let restored = restored.await?;
        log(format_args!("@{by} restored /{}{with}", restored.address));
        Ok(restored)
    })
    .await
}

pub mod asks {
    use super::*;
    use crate::ops::question::{Asked, thousands};

    const BACK: &str = "For 14 days a server admin can restore it.";

    pub async fn delete(server: &Server, cx: &Cx, input: DeleteWorkspace) -> Result<Asked, ApiError> {
        let (me, now, soonest) = (cx.account()?.clone(), server.clock.now(), server.soonest());
        let asked = server.accounts.read(move |tx| {
            account::still_admin(tx, &me, now)?;
            let one = there(tx, &input.address, soonest)?;
            let input = DeleteWorkspace { address: one.address.clone(), ..input };
            if one.deleted_at.is_some() {
                return Asked::already(input, one);
            }
            let people = match one.people_count {
                1 => "1 person".into(),
                count => format!("{} people", thousands(count)),
            };
            let what = format!("/{}, {}", one.address, text::quoted(&one.name));
            // Another one can have the address by then. Somebody more in it changes nothing.
            Ok(Asked::new(input, Some(vec![format!("{what}, {people}"), BACK.into()]))?
                .fixed(vec![what, one.id.to_string()]))
        });
        Ok(asked.await?)
    }
}

/// What is in a new workspace: its name, its owner and `general`.
pub fn first_things(tx: &Transaction, out: &mut Out, owner: &Owner, name: &str, now: Time) -> store::Result<()> {
    let user = NewUser { account: Some(owner.uid), handle: &owner.handle, name: &owner.name, role: Role::Owner };
    let id = store::add_user(tx, &user, now)?;
    let general = store::add_channel(tx, ChannelKind::Public, "general", "", id, now)?;
    store::name_workspace(tx, name, general, now)?;
    push::make_key(tx)?;
    let bodies = [
        EventBody::WorkspaceUpdated { workspace: store::workspace(tx)? },
        EventBody::UserCreated { user: store::me(tx, id)?.user },
        EventBody::ChannelCreated { channel: store::channel(tx, general)? },
    ];
    out.events.extend(bodies.map(Sent::to_everyone));
    channel::enter(tx, out, general, id, id, now)
}

pub async fn update(app: &App, _: &Cx, input: UpdateWorkspace) -> Result<Workspace, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let workspace = app.store.write(move |tx, out| {
        let before = store::workspace(tx)?;
        if before.name == name {
            return Ok(before);
        }
        store::rename_workspace(tx, &name)?;
        let workspace = Workspace { name, ..before };
        out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace: workspace.clone() }));
        Ok(workspace)
    });
    let workspace = workspace.await?;
    app.step().await;
    let (id, name) = (app.id, workspace.name.clone());
    // The next start puts the copy right, so nothing has failed for whoever asked.
    if let Err(e) = app.accounts.write(move |tx, _| store::call_workspace(tx, id, &name)).await {
        log(format_args!("The server still has the old name of /{}: {e}", app.address));
    }
    Ok(workspace)
}
