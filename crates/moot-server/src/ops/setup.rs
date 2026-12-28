use moot_api::{ApiError, ErrorCode, FinishPasskey, SetupDone, Start, StartSetup};

use super::{Cx, account, workspace};
use crate::auth::{Opening, Way, add_person};
use crate::log::event;
use crate::passkeys::{self, New, Person, What, Whose};
use crate::store::{self, Transaction, Uid};
use crate::{Server, auth, text};

pub async fn start(server: &Server, cx: &Cx, input: StartSetup) -> Result<Start, ApiError> {
    let site = cx.site(server)?;
    let StartSetup { token, workspace_name, workspace_address, name, handle } = input;
    let wanted = Wanted::of(&workspace_name, &workspace_address, &name, &handle)?;
    let token = auth::hash(&token);
    server.accounts.read(move |tx| check(tx, &token)).await?;
    let Wanted { workspace_name, address, name, handle } = wanted;
    let uid = auth::uid()?;
    let (options, made) = passkeys::ask_for_new(site, &uid, &handle, &name, Vec::new())?;
    let what = What::Setup { workspace_name, address, token, person: Person { uid, handle, name, made } };
    Ok(Start { attempt: server.attempts.add(Whose::of(cx), site, what, server.clock.now())?, options })
}

pub async fn finish(server: &Server, cx: &Cx, input: FinishPasskey) -> Result<SetupDone, ApiError> {
    let site = cx.site(server)?;
    let called = text::name(&input.name).map_err(|e| e.at("name"))?;
    passkeys::check_size(&input.credential)?;
    let What::Setup { workspace_name, address, token, person } =
        server.attempts.take(&input.attempt, site, server.clock.now())?
    else {
        return Err(passkeys::too_late());
    };
    let Person { uid, handle, name, made } = person;
    let new = passkeys::new_one(site, &made, input.credential, called)?;
    let wanted = Wanted { workspace_name, address, name, handle };
    set_up(server, cx, token, uid, wanted, new).await
}

/// What the first person typed, checked.
struct Wanted {
    workspace_name: String,
    address: String,
    name: String,
    handle: String,
}

impl Wanted {
    fn of(workspace_name: &str, address: &str, name: &str, handle: &str) -> Result<Self, ApiError> {
        Ok(Self {
            workspace_name: text::name(workspace_name).map_err(|e| e.at("workspace_name"))?,
            address: text::address(address).map_err(|e| e.at("workspace_address"))?,
            name: text::name(name).map_err(|e| e.at("name"))?,
            handle: text::handle(handle).map_err(|e| e.at("handle"))?,
        })
    }
}

async fn set_up(
    server: &Server,
    cx: &Cx,
    token: [u8; 32],
    uid: Uid,
    wanted: Wanted,
    new: New,
) -> Result<SetupDone, ApiError> {
    let Wanted { workspace_name, address, name, handle } = wanted;
    let (session, opening) = Opening::of(server, cx)?;
    let account = server.accounts.write(move |tx, out| {
        // Again: somebody else may have been first.
        check(tx, &token)?;
        let account = add_person(tx, out, (uid, &handle, &name), true, &Way::Passkey(Box::new(new)), &opening)?;
        store::remove_setup_link(tx)?;
        Ok(account)
    });
    let account = account.await?;
    event::auth::signed_in { account: account.id, with: "passkey" }.log();
    // Also when there is no workspace in the end: with the account they can make one.
    cx.browser.keep(&session);
    server.step().await;
    let app = workspace::make(server, (account.id, uid), workspace_name, address, |_| Ok(())).await?;
    let (op, by, on, id) = ("setup.finish", Some(account.id), "workspace", Some(app.id));
    event::action::done { op, by, token: None, on, id }.log();
    let workspace = account::mine(&app, uid).await?;
    let workspace = workspace.ok_or_else(|| store::Error::Other("a new workspace has no owner".into()))?;
    Ok(SetupDone { account, workspace })
}

/// Whether there is something to set up, and this is the link for it.
fn check(tx: &Transaction, token: &[u8; 32]) -> store::Result<()> {
    if store::has_accounts(tx)? {
        return Err(ApiError::new(ErrorCode::Conflict, "moot is already set up.").into());
    }
    if !store::is_setup_link(tx, token)? {
        return Err(ApiError::new(ErrorCode::NotFound, "This setup link doesn’t work.").into());
    }
    Ok(())
}
