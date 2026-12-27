use moot_api::{ApiError, CreateBot, ErrorCode, EventBody, List, ListUsers, Role, ShowUser, User, UserRef};

use super::{Cx, Page};
use crate::store::{self, NewUser, Sent};
use crate::{App, auth, text};

pub async fn list(app: &App, _: &Cx, input: ListUsers) -> Result<List<User>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let users = app.store.read(move |tx| store::users(tx, page.after, page.most())).await?;
    Ok(page.list(users, |user| user.id))
}

pub async fn show(app: &App, _: &Cx, input: ShowUser) -> Result<User, ApiError> {
    Ok(app.store.read(move |tx| store::user(tx, &input.user)).await?)
}

pub async fn create_bot(app: &App, _: &Cx, input: CreateBot) -> Result<User, ApiError> {
    let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let (app, now) = (app.clone(), app.clock.now());
    auth::to_the_end(async move {
        // The handles of the accounts stand still meanwhile: no bot gets one of those, also not of somebody who is not in here.
        let _turn = app.turn.clone().lock_owned().await;
        let wanted = handle.clone();
        let of_an_account = app.accounts.read(move |tx| store::account_with(tx, &wanted)).await?.is_some();
        let bot = app.store.write(move |tx, out| {
            if of_an_account || store::has_handle(tx, &handle)? {
                return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
            }
            let id =
                store::add_user(tx, &NewUser { account: None, handle: &handle, name: &name, role: Role::Member }, now)?;
            let bot = store::user(tx, &UserRef::Id(id))?;
            out.events.push(Sent::to_everyone(EventBody::UserCreated { user: bot.clone() }));
            Ok(bot)
        });
        Ok(bot.await?)
    })
    .await
}
