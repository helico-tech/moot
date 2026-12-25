use moot_api::{ApiError, ChannelKind, CompleteSetup, ErrorCode, EventBody, Me, Role, UserKind};

use super::{Cx, channel};
use crate::store::{self, NewUser, Sent, Transaction};
use crate::{App, auth, text};

pub async fn complete(app: &App, cx: &Cx, input: CompleteSetup) -> Result<Me, ApiError> {
    let workspace_name = text::name(&input.workspace_name).map_err(|e| e.at("workspace_name"))?;
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    text::new_password(&input.password).map_err(|e| e.at("password"))?;
    let token = auth::hash(&input.token);
    // Before the password is hashed, so that junk costs no hash.
    app.store.read(move |tx| check(tx, &token)).await?;

    let password_hash = auth::hash_password(app, input.password).await?;
    let session = auth::secret()?;
    let (hash, user_agent, now) = (auth::hash(&session), cx.browser.user_agent.clone(), app.clock.now());
    let me = app.store.write(move |tx, out| {
        check(tx, &token)?;
        let owner = NewUser {
            kind: UserKind::Human,
            handle: &handle,
            name: &name,
            role: Role::Owner,
            password_hash: Some(&password_hash),
        };
        let id = store::add_user(tx, &owner, now)?;
        let me = store::me(tx, id)?;
        let general = store::add_channel(tx, ChannelKind::Public, "general", id, now)?;
        store::name_workspace(tx, &workspace_name, general)?;
        store::remove_setup_link(tx)?;
        store::add_session(tx, id, &hash, &user_agent, now)?;

        let bodies = [
            EventBody::WorkspaceUpdated { workspace: store::workspace(tx)? },
            EventBody::UserCreated { user: me.user.clone() },
            EventBody::ChannelCreated { channel: store::channel(tx, general)? },
        ];
        out.events.extend(bodies.map(|body| Sent { channel_id: None, user_id: None, body }));
        channel::join(tx, out, general, id, id, now)?;
        Ok(me)
    });
    let me = me.await?;
    cx.browser.keep(&session);
    Ok(me)
}

/// Whether there is something to set up, and this is the link for it.
fn check(tx: &Transaction, token: &[u8; 32]) -> store::Result<()> {
    if store::has_users(tx)? {
        return Err(ApiError::new(ErrorCode::Conflict, "moot is already set up.").into());
    }
    if !store::is_setup_link(tx, token)? {
        return Err(ApiError::new(ErrorCode::NotFound, "This setup link doesn’t work.").into());
    }
    Ok(())
}
