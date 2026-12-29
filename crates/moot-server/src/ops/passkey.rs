use moot_api::{
    ApiError, CreatePasskey, DeletePasskey, Done, KeepPasskey, List, Nothing, Passkey, Start, UpdatePasskey,
};

use super::Cx;
use super::allow::{did, going};
use crate::auth::Opening;
pub use crate::credentials::{ENDS, only_here};
use crate::passkeys::{self, What, Whose};
use crate::{Server, credentials, push, store, text};

pub async fn start(server: &Server, cx: &Cx, _: Nothing) -> Result<Start, ApiError> {
    let (site, me) = (cx.site(server)?, cx.account()?);
    let (host, who) = (site.host().to_string(), me.clone());
    let (account, have) = server
        .accounts
        .read(move |tx| {
            credentials::room(tx, &who)?;
            Ok((store::account(tx, who.id)?, store::credential_ids(tx, who.id, &host)?))
        })
        .await?;
    let (options, made) = passkeys::ask_for_new(site, &me.uid, &account.handle, &account.name, have)?;
    let what = What::Another { session: me.session()?.id, made };
    Ok(Start { attempt: server.attempts.add(Whose::of(cx), site, what, server.clock.now())?, options })
}

pub async fn finish(server: &Server, cx: &Cx, input: KeepPasskey) -> Result<Passkey, ApiError> {
    let (site, me) = (cx.site(server)?, cx.account()?.clone());
    let was = *me.session()?;
    // For who asked for it: with the name that they gave it, if they did.
    let question = input.secret.map(|secret| going(server, None, cx, &secret, "passkey.create")).transpose()?;
    let asked = question.as_ref().and_then(|one| one.input["name"].as_str()).map(String::from);
    let name = text::name(&asked.unwrap_or(input.name)).map_err(|e| e.at("name"))?;
    passkeys::check_size(&input.credential)?;
    let now = server.clock.now();
    let made = match server.attempts.take(&input.attempt, site, now)? {
        What::Another { session, made } if session == was.id => made,
        _ => return Err(passkeys::too_late()),
    };
    let new = passkeys::new_one(site, &made, input.credential, name)?;
    let (session, opening) = Opening::of(server, cx)?;
    let passkey = server.accounts.write(move |tx, out| credentials::add(tx, out, &me, &new, &opening, now)).await?;
    cx.browser.keep(&session);
    if let Some(question) = question {
        did(server, &question, &passkey);
    }
    Ok(passkey)
}

pub async fn list(server: &Server, cx: &Cx, _: Nothing) -> Result<List<Passkey>, ApiError> {
    let (me, here) = (cx.account()?.clone(), here(server, cx));
    Ok(server.accounts.read(move |tx| credentials::list(tx, &me, here.as_deref())).await?)
}

pub async fn update(server: &Server, cx: &Cx, input: UpdatePasskey) -> Result<Passkey, ApiError> {
    let (me, here, id) = (cx.account()?.clone(), here(server, cx), input.passkey_id);
    let now = server.clock.now();
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let renamed = server.accounts.write(move |tx, _| credentials::rename(tx, &me, here.as_deref(), id, &name, now));
    Ok(renamed.await?)
}

pub async fn delete(server: &Server, cx: &Cx, input: DeletePasskey) -> Result<Done, ApiError> {
    let me = cx.account()?.clone();
    let (here, id, now) = (here(server, cx), input.passkey_id, server.clock.now());
    let removed =
        server.accounts.write(move |tx, out| credentials::remove(tx, out, &me, here.as_deref(), id, now)).await?;
    push::end_old(server).await;
    Ok(removed)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create(server: &Server, cx: &Cx, input: CreatePasskey) -> Result<Asked, ApiError> {
        let me = cx.account()?.clone();
        let name = input.name.as_deref().map(text::name).transpose().map_err(|e| e.at("name"))?;
        let lines = name.iter().map(|name| text::quoted(name)).collect();
        server.accounts.read(move |tx| credentials::room(tx, &me)).await?;
        Ok(Asked::new(CreatePasskey { name, ..input }, Some(lines))?)
    }

    pub async fn delete(server: &Server, cx: &Cx, input: DeletePasskey) -> Result<Asked, ApiError> {
        let (me, here) = (cx.account()?.clone(), here(server, cx));
        let asked = server.accounts.read(move |tx| {
            let passkey = credentials::removable(tx, &me, here.as_deref(), input.passkey_id)?;
            let line = format!("{}. {ENDS}", text::quoted(&passkey.name));
            Asked::new(input, Some(vec![line]))
        });
        Ok(asked.await?)
    }
}

/// The host name that was asked, when passkeys work there. For a program it is that of the page where a person says yes.
pub fn here(server: &Server, cx: &Cx) -> Option<String> {
    let is_program = cx.asks.account.as_ref().is_some_and(|me| me.token().is_some());
    let site = if is_program { server.sites().first() } else { cx.browser.site.as_ref() };
    site.map(|site| site.host().to_string())
}
