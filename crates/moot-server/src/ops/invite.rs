use moot_api::{
    AcceptInvite, ApiError, CreateInvite, ErrorCode, EventBody, Invite, InviteShown, List, Me, NewInvite, Nothing,
    RevokeInvite, Role, ShowInvite, Time, UserKind, UserRef,
};

use super::{Cx, channel, invalid};
use crate::store::{self, NewUser, Sent, Transaction};
use crate::{App, auth, text};

/// How many can be open at the same time.
const MOST: u32 = 100;
const DAY: i64 = 86_400_000;

pub async fn create(app: &App, cx: &Cx, input: CreateInvite) -> Result<NewInvite, ApiError> {
    cx.session()?;
    let me = cx.caller()?.id;
    if !(1..=30).contains(&input.days) {
        return Err(invalid("Choose 1 to 30 days.").at("days"));
    }
    if !(1..=100).contains(&input.max_uses) {
        return Err(invalid("Choose 1 to 100 people.").at("max_uses"));
    }
    let address = cx.browser.address.as_deref();
    let address = address.ok_or_else(|| invalid("This request doesn’t say at which address people open moot."))?;
    let (token, now) = (auth::secret()?, app.clock.now());
    let url = format!("{address}/invite#{token}");
    let (hash, expires_at) = (auth::hash(&token), Time(now.0 + i64::from(input.days) * DAY));
    let invite = app.store.write(move |tx, _| {
        if store::open_invites(tx, None, now)?.len() >= MOST as usize {
            let text = format!("There are already {MOST} open invites. Revoke one first.");
            return Err(ApiError::new(ErrorCode::Conflict, text).into());
        }
        store::add_invite(tx, &hash, me, now, expires_at, input.max_uses)
    });
    Ok(NewInvite { invite: invite.await?, url })
}

pub async fn list(app: &App, cx: &Cx, _: Nothing) -> Result<List<Invite>, ApiError> {
    let (of, now) = (whose(cx)?, app.clock.now());
    let items = app.store.read(move |tx| store::open_invites(tx, of, now)).await?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn revoke(app: &App, cx: &Cx, input: RevokeInvite) -> Result<Nothing, ApiError> {
    let (of, now) = (whose(cx)?, app.clock.now());
    app.store.write(move |tx, _| store::revoke_invite(tx, input.invite_id, of, now)).await?;
    Ok(Nothing {})
}

/// Whose invites somebody sees and may cancel: their own. `None`: everyone's, for an admin.
fn whose(cx: &Cx) -> Result<Option<i64>, ApiError> {
    let caller = cx.caller()?;
    Ok((caller.role == Role::Member).then_some(caller.id))
}

pub async fn show(app: &App, _: &Cx, input: ShowInvite) -> Result<InviteShown, ApiError> {
    let (token, now) = (auth::hash(&input.token), app.clock.now());
    let shown = app.store.read(move |tx| {
        let invite = store::invite_behind(tx, &token, now)?;
        let by = invite.created_by.map(|id| store::user(tx, &UserRef::Id(id))).transpose()?;
        Ok(InviteShown {
            workspace_name: store::workspace(tx)?.name,
            invited_by: by.map(|user| user.name),
            expires_at: invite.expires_at,
        })
    });
    Ok(shown.await?)
}

pub async fn accept(app: &App, cx: &Cx, input: AcceptInvite) -> Result<Me, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    text::new_password(&input.password).map_err(|e| e.at("password"))?;
    let (token, wanted, now) = (auth::hash(&input.token), handle.clone(), app.clock.now());
    // Before the password is hashed, so that junk costs no hash.
    app.store.read(move |tx| check(tx, &token, &wanted, now)).await?;

    let password_hash = auth::hash_password(app, input.password).await?;
    let session = auth::secret()?;
    let (hash, user_agent, now) = (auth::hash(&session), cx.browser.user_agent.clone(), app.clock.now());
    let me = app.store.write(move |tx, out| {
        // Hashing took a while: somebody else may have had the last use, or the handle.
        let invite = check(tx, &token, &handle, now)?;
        let user = NewUser {
            kind: UserKind::Human,
            handle: &handle,
            name: &name,
            role: Role::Member,
            password_hash: Some(&password_hash),
        };
        let id = store::add_user(tx, &user, now)?;
        store::count_use(tx, invite)?;
        store::add_session(tx, id, &hash, &user_agent, now)?;
        let me = store::me(tx, id)?;
        out.events.push(Sent::to_everyone(EventBody::UserCreated { user: me.user.clone() }));
        channel::enter(tx, out, store::workspace(tx)?.general_id, id, id, now)?;
        Ok(me)
    });
    let me = me.await?;
    cx.browser.keep(&session);
    Ok(me)
}

/// The id of the invite with this token, when it works and nobody has the handle.
fn check(tx: &Transaction, token: &[u8; 32], handle: &str, now: Time) -> store::Result<i64> {
    let invite = store::invite_behind(tx, token, now)?;
    if store::is_taken(tx, handle)? {
        return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken. If it is yours, sign in.")
            .at("handle")
            .into());
    }
    Ok(invite.id)
}
