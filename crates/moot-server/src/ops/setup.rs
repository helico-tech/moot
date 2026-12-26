use moot_api::{ApiError, CompleteSetup, ErrorCode, SetupDone};

use super::{Cx, workspace};
use crate::folder::Owner;
use crate::store::{self, NewAccount, Transaction};
use crate::{Server, auth, text};

pub async fn complete(server: &Server, cx: &Cx, input: CompleteSetup) -> Result<SetupDone, ApiError> {
    let workspace_name = text::name(&input.workspace_name).map_err(|e| e.at("workspace_name"))?;
    let address = text::address(&input.workspace_address).map_err(|e| e.at("workspace_address"))?;
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    text::new_password(&input.password).map_err(|e| e.at("password"))?;
    let token = auth::hash(&input.token);
    // Before the password is hashed, so that junk costs no hash.
    server.accounts.read(move |tx| check(tx, &token)).await?;

    let password_hash = auth::hash_password(server, input.password).await?;
    let (session, uid) = (auth::secret()?, auth::uid()?);
    let (hash, user_agent, now) = (auth::hash(&session), cx.browser.user_agent.clone(), server.clock.now());
    let account = server.accounts.write(move |tx, _| {
        check(tx, &token)?;
        let (handle, name, password_hash) = (&handle, &name, &password_hash);
        let id = store::add_account(tx, &NewAccount { uid, handle, name, password_hash, server_admin: true }, now)?;
        store::add_session(tx, id, &hash, &user_agent, now)?;
        store::remove_setup_link(tx)?;
        store::account(tx, id)
    });
    let account = account.await?;
    // Also when there is no workspace in the end: with the account they can make one.
    cx.browser.keep(&session);
    server.step().await;
    let workspace = workspace::make(server, Owner::of(&account, uid), workspace_name, address).await?;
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
