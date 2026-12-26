use moot_api::{
    AcceptInvite, Account, ApiError, CreateInvite, ErrorCode, EventBody, Invite, InviteShown, List, NewInvite, Nothing,
    RevokeInvite, Role, ShowInvite, Time, UserRef,
};

use super::{Cx, channel, invalid};
use crate::folder::settle;
use crate::store::{self, NewAccount, NewUser, Sent, Transaction};
use crate::{App, auth, log, text};

/// How many can be open at the same time.
const MOST: u32 = 100;
const DAY: i64 = 86_400_000;

pub async fn create(app: &App, cx: &Cx, input: CreateInvite) -> Result<NewInvite, ApiError> {
    let me = cx.with_a_session()?.id;
    if !(1..=30).contains(&input.days) {
        return Err(invalid("Choose 1 to 30 days.").at("days"));
    }
    if !(1..=100).contains(&input.max_uses) {
        return Err(invalid("Choose 1 to 100 people.").at("max_uses"));
    }
    let address = cx.browser.address.as_deref();
    let address = address.ok_or_else(|| invalid("This request doesn’t say at which address people open moot."))?;
    let (token, now) = (auth::secret()?, app.clock.now());
    let url = format!("{address}/{}/invite#{token}", app.address);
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
        Ok(InviteShown {
            workspace_name: store::workspace(tx)?.name,
            invited_by: store::user(tx, &UserRef::Id(invite.created_by))?.name,
            expires_at: invite.expires_at,
        })
    });
    Ok(shown.await?)
}

pub async fn accept(app: &App, cx: &Cx, input: AcceptInvite) -> Result<Account, ApiError> {
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    text::new_password(&input.password).map_err(|e| e.at("password"))?;
    let token = auth::hash(&input.token);
    // Before the password is hashed, so that junk costs no hash.
    works(app, token).await?;
    let wanted = handle.clone();
    app.accounts.read(move |tx| free(tx, &wanted)).await?;

    let password_hash = auth::hash_password(app, input.password).await?;
    let (session, uid) = (auth::secret()?, auth::uid()?);
    let (hash, user_agent, app) = (auth::hash(&session), cx.browser.user_agent.clone(), app.clone());
    let account = auth::to_the_end(async move {
        let _turn = app.turn.clone().lock_owned().await;
        // Hashing took a while: somebody else may have had the last use, or the handle.
        works(&app, token).await?;
        let (now, start, own) = (app.clock.now(), name.clone(), handle.clone());
        let account = app.accounts.write(move |tx, _| {
            free(tx, &own)?;
            let (handle, name, password_hash) = (&own, &start, &password_hash);
            let account = NewAccount { uid, handle, name, password_hash, server_admin: false };
            let id = store::add_account(tx, &account, now)?;
            store::add_session(tx, id, &hash, &user_agent, now)?;
            Ok((store::account(tx, id)?, store::handles(tx)?))
        });
        let (account, handles) = account.await?;
        app.step().await;
        let user = app.store.write(move |tx, out| {
            let invite = store::invite_behind(tx, &token, now)?;
            settle(tx, out, &handles, Some(&handle))?;
            let user = NewUser { account: Some(uid), handle: &handle, name: &name, role: Role::Member };
            let id = store::add_user(tx, &user, now)?;
            store::count_use(tx, invite.id)?;
            out.events.push(Sent::to_everyone(EventBody::UserCreated { user: store::me(tx, id)?.user }));
            channel::enter(tx, out, store::workspace(tx)?.general_id, id, id, now)
        });
        user.await?;
        app.step().await;
        let (id, workspace) = (account.id, app.id);
        // The next start does it again, so nothing has failed for whoever asked.
        if let Err(e) = app.accounts.write(move |tx, _| store::add_membership(tx, id, workspace)).await {
            log(format_args!("The server does not know yet that @{} is in /{}: {e}", account.handle, app.address));
        }
        app.step().await;
        Ok(account)
    });
    let account = account.await?;
    cx.browser.keep(&session);
    Ok(account)
}

/// Whether the invite with this token still lets somebody in.
async fn works(app: &App, token: [u8; 32]) -> Result<(), ApiError> {
    let now = app.clock.now();
    Ok(app.store.read(move |tx| store::invite_behind(tx, &token, now).map(drop)).await?)
}

/// Whether no account has this handle. A bot that has it gives way.
fn free(tx: &Transaction, handle: &str) -> store::Result<()> {
    if store::has_handle(tx, handle)? {
        let text = "That handle is taken. If it is yours, sign in.";
        return Err(ApiError::new(ErrorCode::Conflict, text).at("handle").into());
    }
    Ok(())
}
