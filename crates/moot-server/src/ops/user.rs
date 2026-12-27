use moot_api::{ApiError, ErrorCode, EventBody, File, List, ListUsers, Me, Role, ShowUser, UpdateUser, User, UserKind};

use super::{Cx, Page, file, invalid};
use crate::store::{self, Out, Sent};
use crate::{App, auth, log, text};

/// What a picture of somebody can be: every browser shows these.
const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
/// 2 MB. The web app sends one of 512 px, which is far smaller.
const MAX_PICTURE: u64 = 2_000_000;

pub async fn list(app: &App, _: &Cx, input: ListUsers) -> Result<List<User>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let users = app.store.read(move |tx| store::users(tx, page.after, page.most())).await?;
    Ok(page.list(users, |user| user.id))
}

pub async fn show(app: &App, _: &Cx, input: ShowUser) -> Result<User, ApiError> {
    Ok(app.store.read(move |tx| store::user(tx, &input.user)).await?)
}

pub async fn update(app: &App, cx: &Cx, input: UpdateUser) -> Result<Me, ApiError> {
    let UpdateUser { name, handle, status, avatar, remove_avatar, notify, user } = input;
    let name = name.map(|name| text::name(&name).map_err(|e| e.at("name"))).transpose()?;
    let handle = handle.map(|handle| text::handle(&handle).map_err(|e| e.at("handle"))).transpose()?;
    let status = status.map(|status| text::status(&status).map_err(|e| e.at("status"))).transpose()?;
    if avatar.is_some() && remove_avatar {
        return Err(invalid("Give a picture, or take it away. Not both.").at("remove_avatar"));
    }
    let (caller, app) = (cx.caller()?, app.clone());
    let (me, admin) = (caller.id, caller.role != Role::Member);
    // What follows the first write is done too when whoever asks is gone by then.
    auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile, and of two new names the last one is the account's.
        let _turn = if name.is_some() || handle.is_some() { Some(app.turn.clone().lock_owned().await) } else { None };
        let of_an_account = match handle.clone() {
            Some(handle) => app.accounts.read(move |tx| store::account_with(tx, &handle)).await?.is_some(),
            None => false,
        };
        let new_name = name.clone();
        let written = app.store.write(move |tx, out| {
            let id = match user {
                Some(user) => changeable(&store::user(tx, &user)?, me, admin)?,
                None => me,
            };
            let before = store::me(tx, id)?;
            let mut next = before.clone();
            if let Some(handle) = handle {
                if before.user.kind == UserKind::Human {
                    return Err(invalid("Change your handle in your account.").at("handle").into());
                }
                if of_an_account || store::is_handle_taken(tx, &handle, id)? {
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
            let stays = if remove_avatar { false } else { avatar.is_none() || store::avatar_of(tx, id)? == avatar };
            if let Some(file) = avatar.filter(|_| !stays) {
                fits(&store::loose_file(tx, file, me)?.ok_or_else(|| file::gone().at("avatar"))?)?;
            }
            let old = if stays { Vec::new() } else { store::set_avatar(tx, id, avatar)? };
            let after = store::me(tx, id)?;
            tell(out, &before, &after);
            Ok((after, old, store::uid_of(tx, id)?))
        });
        let (after, old, uid) = written.await?;
        app.step().await;
        app.files.remove(&app.store, old).await;
        if let (Some(name), Some(uid)) = (new_name, uid) {
            // It counts here already, so nothing has failed for whoever asked.
            if let Err(e) = app.accounts.write(move |tx, _| store::set_name(tx, &uid, &name)).await {
                log(format_args!("The account of @{} still has the old name: {e}", after.user.handle));
            }
        }
        Ok(after)
    })
    .await
}

/// The id of somebody whom the caller may change: themselves, and for an admin a bot.
fn changeable(user: &User, me: i64, admin: bool) -> Result<i64, ApiError> {
    let forbidden = |text| Err(ApiError::new(ErrorCode::Forbidden, text));
    match user.kind {
        _ if user.id == me => Ok(me),
        UserKind::Human => forbidden("Only they can change this."),
        UserKind::Bot if !admin => forbidden("Only an admin can do this."),
        UserKind::Bot => Ok(user.id),
    }
}

fn fits(picture: &File) -> Result<(), ApiError> {
    if !PICTURES.contains(&picture.r#type.as_str()) {
        return Err(invalid("Use a PNG, JPEG, GIF or WebP picture.").at("avatar"));
    }
    if picture.size > MAX_PICTURE {
        return Err(invalid("That picture is too big. The limit is 2 MB.").at("avatar"));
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
