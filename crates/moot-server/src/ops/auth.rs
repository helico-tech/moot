use moot_api::{Account, ApiError, ErrorCode, Login, Nothing};

use super::Cx;
use crate::{Server, auth, store, text};

pub async fn login(server: &Server, cx: &Cx, input: Login) -> Result<Account, ApiError> {
    let wrong = || ApiError::new(ErrorCode::Unauthorized, "That handle and password don’t match.");
    text::typed_password(&input.password).map_err(|e| e.at("password"))?;
    // One that nobody can have is one that nobody has.
    let handle = text::handle(&input.handle).unwrap_or_default();
    let lock = server.accounts.read(move |tx| store::lock_of(tx, &handle)).await?;
    let password_hash = lock.as_ref().map(|lock| lock.password_hash.clone());
    let fits = auth::check_password(server, input.password, password_hash).await?;
    let Some(lock) = lock.filter(|_| fits) else { return Err(wrong()) };

    let session = auth::secret()?;
    let (hash, user_agent, now) = (auth::hash(&session), cx.browser.user_agent.clone(), server.clock.now());
    let account = server.accounts.write(move |tx, out| {
        // Checking the password took a while.
        if !store::still_fits(tx, lock.account_id, &lock.password_hash)? {
            return Ok(None);
        }
        store::add_session(tx, lock.account_id, &hash, &user_agent, now)?;
        if store::end_old_sessions(tx, lock.account_id)? {
            out.check.push(lock.account_id);
        }
        store::account(tx, lock.account_id).map(Some)
    });
    let account = account.await?.ok_or_else(wrong)?;
    cx.browser.keep(&session);
    Ok(account)
}

pub async fn logout(server: &Server, cx: &Cx, _: Nothing) -> Result<Nothing, ApiError> {
    let (session, id) = (cx.account()?.session, cx.account()?.id);
    let end = server.accounts.write(move |tx, out| {
        store::end_session(tx, session)?;
        out.check.push(id);
        Ok(())
    });
    end.await?;
    cx.browser.forget();
    Ok(Nothing {})
}
