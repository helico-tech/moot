use moot_api::{
    Action, ApiError, CreateWorkspace, DeleteWorkspace, ErrorCode, EventBody, List, ListActions, Nothing,
    RestoreWorkspace, Role, ServerWorkspace, Time, UpdateWorkspace, Workspace,
};

use super::{Cx, account};
use crate::directory::{self, room, there};
use crate::folder::Owner;
use crate::log::{self, event};
use crate::store::{self, Out, Sent, Transaction, Uid};
use crate::{App, Server, auth, push, text};

/// From the server's own database: no workspace is opened for it.
pub async fn list(server: &Server, _: &Cx, _: Nothing) -> Result<List<ServerWorkspace>, ApiError> {
    let soonest = server.soonest();
    let all = server.accounts.read(move |tx| store::all_workspaces(tx, soonest)).await?;
    Ok(account::by_name(all, |one| (&one.name, one.id)))
}

pub async fn create(
    server: &Server,
    cx: &Cx,
    input: CreateWorkspace,
    actor: store::Actor,
) -> Result<ServerWorkspace, ApiError> {
    let (name, address) = directory::details(&input)?;
    let (me, now, held) = (cx.account()?.clone(), server.clock.now(), address.clone());
    let whose = (me.id, me.uid);
    let may = move |tx: &Transaction| {
        // It can have waited behind many others.
        account::still_admin(tx, &me, now)?;
        room(tx)?;
        Ok(Some(actor))
    };
    make(server, whose, name, address, may).await?;
    let made = server.accounts.read(move |tx| there(tx, &held, now)).await?;
    Ok(made)
}

/// Makes a workspace, in turn with everything else that writes a handle. It goes on when whoever asked has gone. `may`: whether
/// they still can, once it is their turn.
pub async fn make(
    server: &Server,
    (account, uid): (i64, Uid),
    name: String,
    address: String,
    may: impl FnOnce(&Transaction) -> store::Result<Option<store::Actor>> + Send + 'static,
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
pub async fn delete(
    server: &Server,
    cx: &Cx,
    input: DeleteWorkspace,
    actor: store::Actor,
) -> Result<ServerWorkspace, ApiError> {
    let (server, now) = (server.clone(), server.clock.now());
    let me = cx.account()?.clone();
    auth::to_the_end(async move {
        let _turn = server.turn.clone().lock_owned().await;
        let soonest = server.soonest();
        let deleted =
            server.accounts.write(move |tx, out| directory::delete(tx, out, &me, actor, &input.address, now, soonest));
        let (one, is_new) = deleted.await?;
        if !is_new {
            return Ok(one);
        }
        server.step().await;
        server.remove(&one.address);
        Ok(one)
    })
    .await
}

pub async fn restore(
    server: &Server,
    cx: &Cx,
    input: RestoreWorkspace,
    actor: store::Actor,
) -> Result<ServerWorkspace, ApiError> {
    let server = server.clone();
    let me = cx.account()?.clone();
    auth::to_the_end(async move {
        let address = input.address;
        let look = || {
            let (me, address, now, soonest) = (me.clone(), address.clone(), server.clock.now(), server.soonest());
            server.accounts.read(move |tx| {
                account::still_admin(tx, &me, now)?;
                let one = there(tx, &address, soonest)?;
                if one.deleted_at.is_some() {
                    room(tx)?;
                }
                Ok(one)
            })
        };
        let one = look().await?;
        if one.deleted_at.is_none() {
            return Ok(one);
        }
        // Before its turn: whoever is still at work in it may wait for theirs too.
        let is_let_go = server.let_go(one.id).await;
        let _turn = server.turn.clone().lock_owned().await;
        let one = look().await?;
        if one.deleted_at.is_none() {
            return Ok(one);
        }
        if !is_let_go || !server.is_let_go(one.id) {
            let text = "This workspace is still closing. Try again.";
            log::failed(ErrorCode::Unavailable, "somebody still works in it".into());
            return Err(ApiError::new(ErrorCode::Unavailable, text));
        }
        let (me, now, at) = (me.clone(), server.clock.now(), one.address.clone());
        let restored = server.reopen(&one, move |tx, out| {
            // It took a while to open.
            account::still_admin(tx, &me, now)?;
            let restored = there(tx, &at, now)?;
            out.note(actor.on("workspace", restored.id));
            Ok(restored)
        });
        Ok(restored.await?)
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
    crate::membership::first_things(tx, out, owner, name, now, push::make_key)
}

pub async fn update(app: &App, _: &Cx, input: UpdateWorkspace, actor: store::Actor) -> Result<Workspace, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let workspace = app.store.write(move |tx, out| {
        let before = store::workspace(tx)?;
        if before.name == name {
            return Ok(before);
        }
        store::rename_workspace(tx, &name)?;
        out.note(actor.on("workspace", before.id));
        let workspace = Workspace { name, ..before };
        out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace: workspace.clone() }));
        Ok(workspace)
    });
    let workspace = workspace.await?;
    app.step().await;
    let (id, name) = (app.id, workspace.name.clone());
    // The next start puts the copy right, so nothing has failed for whoever asked.
    if let Err(e) = app.accounts.write(move |tx, _| store::call_workspace(tx, id, &name)).await {
        let (what, cause) = ("workspace_name", (&e).into());
        event::db::not_copied { what, workspace: id, account: None, user: None, cause }.log();
    }
    Ok(workspace)
}

pub async fn list_actions(app: &App, cx: &Cx, input: ListActions) -> Result<List<Action>, ApiError> {
    let (caller, clock) = (cx.caller()?.clone(), app.clock.clone());
    let page = super::Page::of(input.limit, input.cursor.as_deref())?;
    let items = app
        .store
        .read(move |tx| {
            let now = clock.now();
            let viewer = store::rights(tx, &caller, now)?;
            if viewer.role == Role::Member {
                return Err(viewer.refusal(super::ADMINS).into());
            }
            store::actions(tx, Some(viewer.id), input.user, page.after, page.most(), now)
        })
        .await?;
    Ok(page.list(items, |one| one.id))
}
