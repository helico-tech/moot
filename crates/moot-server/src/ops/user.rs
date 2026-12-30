use moot_api::{
    ApiError, CreateBot, DeactivateUser, ErrorCode, EventBody, File, List, ListUsers, Me, OneUser, Role, SetRole, Time,
    UpdateUser, User, UserKind, UserRef,
};

use super::{ADMINS, Cx, file, invalid};
use crate::auth::Caller;
use crate::log::event;
use crate::membership::{STOPS, beneath, conflict, owners_only};
use crate::store::{self, Out, Sent, Transaction, Uid};
use crate::{App, auth, membership, text};

/// What a picture of somebody can be: every browser shows these.
const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
/// 2 MB. The web app sends one of 512 px, which is far smaller.
const MAX_PICTURE: u64 = 2_000_000;

pub async fn list(app: &App, _: &Cx, input: ListUsers) -> Result<List<User>, ApiError> {
    Ok(app.store.read(membership::list_users(input)?).await?)
}

pub async fn show(app: &App, _: &Cx, input: OneUser) -> Result<User, ApiError> {
    Ok(app.store.read(move |tx| membership::show_user(tx, input)).await?)
}

pub async fn update(app: &App, cx: &Cx, input: UpdateUser, actor: store::Actor) -> Result<Me, ApiError> {
    let UpdateUser { name, handle, status, avatar_id, remove_avatar, notify, user } = input;
    let name = name.map(|name| text::name(&name).map_err(|e| e.at("name"))).transpose()?;
    let handle = handle.map(|handle| text::handle(&handle).map_err(|e| e.at("handle"))).transpose()?;
    let status = status.map(|status| text::status(&status).map_err(|e| e.at("status"))).transpose()?;
    if avatar_id.is_some() && remove_avatar {
        return Err(invalid("Give a picture, or take it away. Not both.").at("remove_avatar"));
    }
    let (caller, app, now) = (cx.caller()?.clone(), app.clone(), app.clock.now());
    // What follows the first write is done too when whoever asks is gone by then.
    auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile, and of two new names the last one is the account's.
        let _turn = if name.is_some() || handle.is_some() { Some(app.my_turn().await?) } else { None };
        let of_an_account = match handle.clone() {
            Some(handle) => !app.accounts.read(move |tx| store::handle_is_free(tx, &handle, None, now)).await?,
            None => false,
        };
        let new_name = name.clone();
        let written = app.store.write(move |tx, out| {
            let caller = store::rights(tx, &caller, now)?;
            let id = match user {
                Some(user) => changeable(&store::user(tx, &user)?, &caller)?,
                None => caller.id,
            };
            let before = store::me(tx, id)?;
            let mut next = before.clone();
            if let Some(handle) = handle {
                if before.user.kind == UserKind::Human {
                    return Err(invalid("Change your handle in your account.").at("handle").into());
                }
                // It keeps the one that it has, also when somebody elsewhere has taken that for their account since.
                if handle != before.user.handle && (of_an_account || store::is_handle_taken(tx, &handle, Some(id))?) {
                    return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
                }
                next.user.handle = handle;
            }
            next.user.name = name.unwrap_or(next.user.name);
            next.user.status = status.unwrap_or(next.user.status);
            next.notify = notify.unwrap_or(next.notify);
            if next != before {
                store::set_profile(tx, &next)?;
            }
            let stays =
                if remove_avatar { false } else { avatar_id.is_none() || store::avatar_of(tx, id)? == avatar_id };
            if let Some(file) = avatar_id.filter(|_| !stays) {
                fits(&store::loose_file(tx, file, caller.id)?.ok_or_else(|| file::gone().at("avatar_id"))?)?;
            }
            let old = if stays { Vec::new() } else { store::set_avatar(tx, id, avatar_id)? };
            let after = store::me(tx, id)?;
            tell(out, &before, &after);
            if after != before {
                out.note(actor.on("user", id).of(id));
            }
            Ok((after, old, store::uid_of(tx, id)?))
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

/// The id of somebody whom the caller may change: themselves, and for an admin a bot.
fn changeable(user: &User, caller: &Caller) -> Result<i64, ApiError> {
    match user.kind {
        _ if user.id == caller.id => Ok(user.id),
        UserKind::Human => Err(ApiError::new(ErrorCode::Forbidden, "Only they can change this.")),
        UserKind::Bot if caller.role == Role::Member => Err(caller.refusal(ADMINS)),
        UserKind::Bot => Ok(user.id),
    }
}

fn fits(picture: &File) -> Result<(), ApiError> {
    if !PICTURES.contains(&picture.r#type.as_str()) {
        return Err(invalid("Use a PNG, JPEG, GIF or WebP picture.").at("avatar_id"));
    }
    if picture.size > MAX_PICTURE {
        return Err(invalid("That picture is too big. The limit is 2 MB.").at("avatar_id"));
    }
    Ok(())
}

/// Everybody hears what they can see, and only whose it is what they want to hear of.
fn tell(out: &mut Out, before: &Me, after: &Me) {
    if after.user != before.user {
        out.events.push(Sent::to_everyone(EventBody::UserUpdated { user: after.user.clone() }));
    }
    if after.notify != before.notify {
        let body = EventBody::NotifyUpdated { notify: after.notify, membership: None };
        out.events.push(Sent { channel_id: None, user_id: Some(after.user.id), body });
    }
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

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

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
        let asked = app.store.read(move |tx| membership::ask_deactivate(tx, &caller, input, now));
        Ok(asked.await?.0)
    }
}

pub async fn deactivate(app: &App, cx: &Cx, input: DeactivateUser, actor: store::Actor) -> Result<User, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    move_out_or_in(app, false, move |tx, out| membership::deactivate(tx, out, &caller, input, actor, now)).await
}

pub async fn reactivate(app: &App, cx: &Cx, input: OneUser, actor: store::Actor) -> Result<User, ApiError> {
    let (caller, now) = (cx.caller()?.clone(), app.clock.now());
    move_out_or_in(app, true, move |tx, out| membership::reactivate(tx, out, &caller, input, actor, now)).await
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
    let bot = membership::Bot::new(input)?;
    let (app, now, me) = (app.clone(), app.clock.now(), cx.caller()?.id);
    auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile: no bot gets one of those, also not of somebody who is not in here.
        let _turn = app.my_turn().await?;
        let wanted = bot.handle.clone();
        let of_an_account = !app.accounts.read(move |tx| store::handle_is_free(tx, &wanted, None, now)).await?;
        let make = app.maker(me);
        let bot = app.store.write(move |tx, out| bot.create(tx, out, of_an_account, actor, now, make));
        Ok(bot.await?)
    })
    .await
}
