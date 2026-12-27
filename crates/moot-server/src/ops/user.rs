use moot_api::{ApiError, ErrorCode, EventBody, List, ListUsers, OneUser, Role, SetRole, User, UserKind, UserRef};

use super::{Cx, Page, admins_only, invalid};
use crate::store::{self, Sent, Transaction, Uid};
use crate::{App, auth, log};

pub async fn list(app: &App, _: &Cx, input: ListUsers) -> Result<List<User>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let users = app.store.read(move |tx| store::users(tx, page.after, page.most())).await?;
    Ok(page.list(users, |user| user.id))
}

pub async fn show(app: &App, _: &Cx, input: OneUser) -> Result<User, ApiError> {
    Ok(app.store.read(move |tx| store::user(tx, &input.user)).await?)
}

/// Who asks, and whom they want to do something to. Looked up in the transaction that does it: whoever asks can have lost their role, or
/// their place, since the request came in.
fn beneath(tx: &Transaction, me: i64, who: &UserRef) -> store::Result<(User, User)> {
    let me = store::user(tx, &UserRef::Id(me))?;
    if me.deactivated_at.is_some() {
        return Err(auth::no_workspace().into());
    }
    if me.role == Role::Member {
        return Err(admins_only().into());
    }
    let user = store::user(tx, who)?;
    if user.role == Role::Owner && me.role != Role::Owner {
        return Err(owners_only().into());
    }
    Ok((me, user))
}

fn owners_only() -> ApiError {
    ApiError::new(ErrorCode::Forbidden, "Only an owner can do this.")
}

fn conflict(text: impl Into<String>) -> store::Error {
    ApiError::new(ErrorCode::Conflict, text).into()
}

pub async fn set_role(app: &App, cx: &Cx, input: SetRole) -> Result<User, ApiError> {
    let me = cx.with_a_session()?.id;
    let SetRole { user, role } = input;
    let changed = app.store.write(move |tx, out| {
        let (me, user) = beneath(tx, me, &user)?;
        if role == Role::Owner && me.role != Role::Owner {
            return Err(owners_only().into());
        }
        if user.kind == UserKind::Bot {
            return Err(invalid("A bot can’t be an admin or an owner.").into());
        }
        if user.deactivated_at.is_some() {
            return Err(conflict(format!("{} is deactivated.", user.name)));
        }
        if user.role == role {
            return Ok(user);
        }
        if user.role == Role::Owner && store::is_last_owner(tx, user.id)? {
            return Err(conflict("Make someone else an owner first."));
        }
        store::set_role(tx, user.id, role)?;
        if role == Role::Member {
            // They know the secrets of those, and a member has no bots.
            out.check.extend(store::remove_tokens_for_bots(tx, user.id)?);
        }
        let user = User { role, ..user };
        out.events.push(Sent::to_everyone(EventBody::UserUpdated { user: user.clone() }));
        Ok(user)
    });
    Ok(changed.await?)
}

pub async fn deactivate(app: &App, cx: &Cx, input: OneUser) -> Result<User, ApiError> {
    let (me, now) = (cx.caller()?.id, app.clock.now());
    move_out_or_in(app, false, move |tx, out| {
        let (me, user) = beneath(tx, me, &input.user)?;
        // So the last owner stays too: only an owner gets here for an owner, and that is another one.
        if user.id == me.id {
            return Err(conflict("You can’t deactivate yourself."));
        }
        if user.deactivated_at.is_some() {
            return Ok(user);
        }
        store::deactivate(tx, user.id, now)?;
        out.check.push(user.id);
        out.check.extend(store::remove_tokens(tx, user.id)?);
        // They may still have one, and could come in with it as somebody new.
        store::revoke_open_invites(tx, now)?;
        let user = User { deactivated_at: Some(now), ..user };
        out.events.push(Sent::to_everyone(EventBody::UserDeactivated { user: user.clone() }));
        Ok(user)
    })
    .await
}

pub async fn reactivate(app: &App, cx: &Cx, input: OneUser) -> Result<User, ApiError> {
    let me = cx.caller()?.id;
    move_out_or_in(app, true, move |tx, out| {
        let (_, user) = beneath(tx, me, &input.user)?;
        if user.deactivated_at.is_none() {
            return Ok(user);
        }
        store::reactivate(tx, user.id)?;
        let user = User { deactivated_at: None, ..user };
        out.events.push(Sent::to_everyone(EventBody::UserUpdated { user: user.clone() }));
        Ok(user)
    })
    .await
}

/// Does this in the workspace, and then lets the server know who is in it: contract.md, section 2, "When a write needs both
/// databases". Also when nothing changed: then it puts right what an earlier one left.
async fn move_out_or_in(
    app: &App,
    is_in: bool,
    change: impl FnOnce(&Transaction, &mut store::Out) -> store::Result<User> + Send + 'static,
) -> Result<User, ApiError> {
    let app = app.clone();
    auth::to_the_end(async move {
        // Whoever joins meanwhile writes the same two.
        let _turn = app.turn.clone().lock_owned().await;
        let changed = app.store.write(move |tx, out| {
            let user = change(tx, out)?;
            Ok((store::account_of(tx, user.id)?, user))
        });
        let (account, user): (Option<Uid>, User) = changed.await?;
        app.step().await;
        if let Some(uid) = account {
            let workspace = app.id;
            let told = app.accounts.write(move |tx, _| store::set_membership(tx, &uid, workspace, is_in));
            // The next start does it again, so nothing has failed for whoever asked.
            if let Err(e) = told.await {
                let what = if is_in { "is back in" } else { "is out of" };
                log(format_args!("The server does not know yet that @{} {what} /{}: {e}", user.handle, app.address));
            }
            app.step().await;
        }
        Ok(user)
    })
    .await
}
