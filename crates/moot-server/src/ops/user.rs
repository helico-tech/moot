use moot_api::{
    ApiError, CreateBot, DeactivateUser, ErrorCode, EventBody, List, ListUsers, Me, OneUser, Role, SetRole, Time,
    UpdateUser, User, UserKind, UserRef,
};

use super::{ADMINS, Cx, Page, invalid};
use crate::auth::Caller;
use crate::log::event;
use crate::store::{self, NewUser, Sent, Transaction, Uid};
use crate::{App, auth, profile, text};

pub async fn list(app: &App, _: &Cx, input: ListUsers) -> Result<List<User>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let users = app.store.read(move |tx| store::users(tx, page.after, page.most())).await?;
    Ok(page.list(users, |user| user.id))
}

pub async fn show(app: &App, _: &Cx, input: OneUser) -> Result<User, ApiError> {
    Ok(app.store.read(move |tx| store::user(tx, &input.user)).await?)
}

pub async fn update(app: &App, cx: &Cx, input: UpdateUser, actor: store::Actor) -> Result<Me, ApiError> {
    let mut update = profile::Update::new(input)?;
    let (caller, app, now) = (cx.caller()?.clone(), app.clone(), app.clock.now());
    // What follows the first write is done too when whoever asks is gone by then.
    auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile, and of two new names the last one is the account's.
        let _turn = if update.name.is_some() || update.handle.is_some() { Some(app.my_turn().await?) } else { None };
        let of_an_account = match update.handle.clone() {
            Some(handle) => !app.accounts.read(move |tx| store::handle_is_free(tx, &handle, None, now)).await?,
            None => false,
        };
        let new_name = update.name.clone();
        let written = app.store.write(move |tx, out| {
            let caller = store::rights(tx, &caller, now)?;
            let before = update.target(tx, &caller)?;
            let (after, old) = update.apply(tx, out, &caller, actor, before, of_an_account)?;
            let uid = store::uid_of(tx, after.user.id)?;
            Ok((after, old, uid))
        });
        let (after, old, uid) = written.await?;
        app.step().await;
        app.files.remove(&app.store, old).await;
        if let (Some(name), Some(uid)) = (new_name, uid) {
            // It counts here already, so nothing has failed for whoever asked.
            if let Err(e) = app.accounts.write(move |tx, _| store::set_name(tx, &uid, &name)).await {
                let (workspace, user) = (app.id, Some(after.user.id));
                event::db::not_copied { what: "name", workspace, account: None, user, cause: (&e).into() }.log();
            }
        }
        Ok(after)
    })
    .await
}

/// Who asks, and whom they want to do something to.
fn beneath(tx: &Transaction, caller: &Caller, who: &UserRef, now: Time) -> store::Result<(Caller, User)> {
    let me = store::rights(tx, caller, now)?;
    if me.role == Role::Member {
        return Err(me.refusal(ADMINS).into());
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

/// Whose role somebody can change to this one, as they are now.
fn who_changes(tx: &Transaction, caller: &Caller, input: &SetRole, now: Time) -> store::Result<User> {
    let (me, user) = beneath(tx, caller, &input.user, now)?;
    if input.role == Role::Owner && me.role != Role::Owner {
        return Err(owners_only().into());
    }
    if user.kind == UserKind::Bot {
        return Err(invalid("A bot can’t be an admin or an owner.").into());
    }
    if user.deactivated_at.is_some() {
        return Err(conflict(format!("{} is deactivated.", user.name)));
    }
    if user.role == Role::Owner && input.role != Role::Owner && store::is_last_owner(tx, user.id)? {
        return Err(conflict("Make someone else an owner first."));
    }
    Ok(user)
}

fn word(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

pub async fn set_role(app: &App, cx: &Cx, input: SetRole, actor: store::Actor) -> Result<User, ApiError> {
    let (caller, now, role) = (cx.caller()?.clone(), app.clock.now(), input.role);
    let changed = app.store.write(move |tx, out| {
        let user = who_changes(tx, &caller, &input, now)?;
        if user.role == role {
            return Ok(user);
        }
        store::set_role(tx, user.id, role)?;
        out.note(actor.on("user", user.id).of(user.id).role(word(role)));
        store::forget_manage(tx, user.id)?;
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

/// Whom somebody can take out. Not themselves: so the last owner stays too, because only an owner gets here for an owner, and that is
/// another one.
fn removable(tx: &Transaction, caller: &Caller, who: &UserRef, now: Time) -> store::Result<User> {
    let (me, user) = beneath(tx, caller, who, now)?;
    if user.id == me.id { Err(conflict("You can’t deactivate yourself.")) } else { Ok(user) }
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    /// What somebody made as an admin ends when they are none any more, and does not come back with them.
    const STOPS: &str = "Bots whose token they made, and webhooks they made, stop until an admin makes new ones.";

    pub async fn set_role(app: &App, cx: &Cx, input: SetRole) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let asked = app.store.read(move |tx| {
            let user = who_changes(tx, &caller, &input, now)?;
            let (was, next) = (word(user.role), word(input.role));
            let line = format!("@{}, {}: from {was} to {next}", user.handle, text::quoted(&user.name));
            // The web app says the same in its dialogs: `the_web_app_says_the_same`.
            let means = match input.role {
                Role::Owner => Some("An owner can do everything you can, also change your role or deactivate you."),
                Role::Admin => None,
                Role::Member => Some(STOPS),
            };
            let lines = std::iter::once(line).chain(means.map(Into::into)).collect();
            let input = SetRole { user: UserRef::Id(user.id), ..input };
            if user.role == input.role { Asked::already(input, user) } else { Asked::new(input, Some(lines)) }
        });
        Ok(asked.await?)
    }

    pub async fn deactivate(app: &App, cx: &Cx, input: DeactivateUser) -> Result<Asked, ApiError> {
        let (caller, now) = (cx.caller()?.clone(), app.clock.now());
        let asked = app.store.read(move |tx| {
            let user = removable(tx, &caller, &input.user, now)?;
            let is_in = user.deactivated_at.is_none();
            let line = format!("@{}, {}", user.handle, text::quoted(&user.name));
            let lines = match user.kind {
                UserKind::Bot => vec![line, "Its tokens stop working at once, and it can’t post any more.".into()],
                UserKind::Human => vec![
                    line,
                    format!("Open invite links stop working, so make new ones. {STOPS}"),
                    // Who is one is not for an admin of a workspace to know.
                    "If they are a server admin, they can still get in with a sign-in link. A server admin can take that \
                     away first, in Server settings, People."
                        .into(),
                ],
            };
            Asked::new(DeactivateUser { user: UserRef::Id(user.id), ..input }, is_in.then_some(lines))
        });
        Ok(asked.await?)
    }
}

pub async fn deactivate(app: &App, cx: &Cx, input: DeactivateUser, actor: store::Actor) -> Result<User, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    move_out_or_in(app, false, move |tx, out| {
        let user = removable(tx, &caller, &input.user, now)?;
        if user.deactivated_at.is_some() {
            return Ok(user);
        }
        store::deactivate(tx, user.id, now)?;
        out.note(actor.on("user", user.id).of(user.id));
        out.check.push(user.id);
        out.check.extend(store::remove_tokens(tx, user.id)?);
        if user.kind == UserKind::Human {
            // They may still have one, and could come in with it as somebody new. A bot never sees one.
            store::revoke_open_invites(tx, now)?;
        }
        let user = User { deactivated_at: Some(now), ..user };
        out.events.push(Sent::to_everyone(EventBody::UserDeactivated { user: user.clone() }));
        Ok(user)
    })
    .await
}

pub async fn reactivate(app: &App, cx: &Cx, input: OneUser, actor: store::Actor) -> Result<User, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    move_out_or_in(app, true, move |tx, out| {
        let (_, user) = beneath(tx, &caller, &input.user, now)?;
        if user.deactivated_at.is_none() {
            return Ok(user);
        }
        store::reactivate(tx, user.id)?;
        out.note(actor.on("user", user.id).of(user.id).role("member"));
        let user = User { deactivated_at: None, role: Role::Member, ..user };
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
        let _turn = app.my_turn().await?;
        let changed = app.store.write(move |tx, out| {
            let user = change(tx, out)?;
            Ok((store::uid_of(tx, user.id)?, user))
        });
        let (account, user): (Option<Uid>, User) = changed.await?;
        app.step().await;
        if let Some(uid) = account {
            let workspace = app.id;
            let told = app.accounts.write(move |tx, _| store::set_membership(tx, &uid, workspace, is_in));
            // The next start does it again, so nothing has failed for whoever asked.
            if let Err(e) = told.await {
                let (what, user) = (if is_in { "is_in" } else { "is_out" }, Some(user.id));
                event::db::not_copied { what, workspace, account: None, user, cause: (&e).into() }.log();
            }
            app.step().await;
        }
        Ok(user)
    })
    .await
}

pub async fn create_bot(app: &App, cx: &Cx, input: CreateBot, actor: store::Actor) -> Result<User, ApiError> {
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let (app, now, me) = (app.clone(), app.clock.now(), cx.caller()?.id);
    auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile: no bot gets one of those, also not of somebody who is not in here.
        let _turn = app.my_turn().await?;
        let wanted = handle.clone();
        let of_an_account = !app.accounts.read(move |tx| store::handle_is_free(tx, &wanted, None, now)).await?;
        let room = app.clone();
        let bot = app.store.write(move |tx, out| {
            if of_an_account || store::is_handle_taken(tx, &handle, None)? {
                return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
            }
            room.may_make(me)?;
            let id =
                store::add_user(tx, &NewUser { account: None, handle: &handle, name: &name, role: Role::Member }, now)?;
            let bot = store::user(tx, &UserRef::Id(id))?;
            out.note(actor.on("user", id).of(id));
            out.events.push(Sent::to_everyone(EventBody::UserCreated { user: bot.clone() }));
            Ok(bot)
        });
        Ok(bot.await?)
    })
    .await
}
