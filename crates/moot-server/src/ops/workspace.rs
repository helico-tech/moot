use moot_api::{
    ApiError, ChannelKind, CreateWorkspace, EventBody, List, MyWorkspace, Nothing, Role, ServerWorkspace, Time,
    UpdateWorkspace, Workspace,
};

use super::{Cx, account, channel};
use crate::folder::Owner;
use crate::store::{self, NewUser, Out, Sent, Transaction, Uid};
use crate::{App, Server, auth, log, push, text};

/// From the server's own database: no workspace is opened for it.
pub async fn list(server: &Server, _: &Cx, _: Nothing) -> Result<List<ServerWorkspace>, ApiError> {
    let all = server.accounts.read(store::all_workspaces).await?;
    Ok(account::by_name(all, |one| (&one.name, one.id)))
}

pub async fn create(server: &Server, cx: &Cx, input: CreateWorkspace) -> Result<MyWorkspace, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let address = text::address(&input.address).map_err(|e| e.at("address"))?;
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let whose = (me.id, me.uid);
    // It can have waited behind many others, and nobody can take a workspace away again.
    make(server, whose, name, address, move |tx| account::still_admin(tx, &me, now).map(drop)).await
}

/// Makes a workspace, in turn with everything else that writes a handle. It goes on when whoever asked has gone. `may`: whether
/// they still can, once it is their turn.
pub async fn make(
    server: &Server,
    (account, uid): (i64, Uid),
    name: String,
    address: String,
    may: impl FnOnce(&Transaction) -> store::Result<()> + Send + 'static,
) -> Result<MyWorkspace, ApiError> {
    let server = server.clone();
    auth::to_the_end(async move {
        let _turn = server.turn.clone().lock_owned().await;
        // Not before their turn: the handle can have changed since.
        let account = server.accounts.read(move |tx| store::account(tx, account)).await?;
        let app = server.make(Owner::of(&account, uid), name, address, may).await?;
        let mine = account::mine(&app, uid).await?;
        Ok(mine.ok_or_else(|| store::Error::Other("a new workspace has no owner".into()))?)
    })
    .await
}

/// What is in a new workspace: its name, its owner and `general`.
pub fn first_things(tx: &Transaction, out: &mut Out, owner: &Owner, name: &str, now: Time) -> store::Result<()> {
    let user = NewUser { account: Some(owner.uid), handle: &owner.handle, name: &owner.name, role: Role::Owner };
    let id = store::add_user(tx, &user, now)?;
    let general = store::add_channel(tx, ChannelKind::Public, "general", "", id, now)?;
    store::name_workspace(tx, name, general)?;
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
