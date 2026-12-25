use moot_api::{ApiError, ErrorCode, Login, Me, Nothing};

use super::Cx;
use crate::{App, auth, store, text};

pub async fn login(app: &App, cx: &Cx, input: Login) -> Result<Me, ApiError> {
    let wrong = || ApiError::new(ErrorCode::Unauthorized, "That handle and password don’t match.");
    text::typed_password(&input.password).map_err(|e| e.at("password"))?;
    // One that nobody can have is one that nobody has.
    let handle = text::handle(&input.handle).unwrap_or_default();
    let lock = app.store.read(move |tx| store::lock_of(tx, &handle)).await?;
    let password_hash = lock.as_ref().map(|lock| lock.password_hash.clone());
    let fits = auth::check_password(app, input.password, password_hash).await?;
    let Some(lock) = lock.filter(|_| fits) else { return Err(wrong()) };
    if lock.deactivated {
        return Err(ApiError::new(ErrorCode::Forbidden, "This account is deactivated. Ask an admin."));
    }

    let session = auth::secret()?;
    let (hash, user_agent, now) = (auth::hash(&session), cx.browser.user_agent.clone(), app.clock.now());
    let me = app.store.write(move |tx, out| {
        // Checking the password took a while.
        if !store::still_fits(tx, lock.user_id, &lock.password_hash)? {
            return Ok(None);
        }
        store::add_session(tx, lock.user_id, &hash, &user_agent, now)?;
        if store::end_old_sessions(tx, lock.user_id)? {
            out.check.push(lock.user_id);
        }
        store::me(tx, lock.user_id).map(Some)
    });
    let me = me.await?.ok_or_else(wrong)?;
    cx.browser.keep(&session);
    Ok(me)
}

pub async fn logout(app: &App, cx: &Cx, _: Nothing) -> Result<Nothing, ApiError> {
    let (session, user_id) = (cx.session()?, cx.caller()?.id);
    let end = app.store.write(move |tx, out| {
        store::end_session(tx, session)?;
        out.check.push(user_id);
        Ok(())
    });
    end.await?;
    cx.browser.forget();
    Ok(Nothing {})
}
