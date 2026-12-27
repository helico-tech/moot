use moot_api::{
    ApiError, CreatePasskey, DeletePasskey, Done, ErrorCode, KeepPasskey, List, Nothing, Passkey, Start, UpdatePasskey,
};

use super::allow::{did, going};
use super::{Cx, Place};
use crate::auth::{OpenSession, Opening, SignedIn, With, still_there};
use crate::passkeys::{self, What, Whose};
use crate::store::{self, Transaction};
use crate::{Server, push, text};

/// How many one account has.
const MOST: u32 = 20;

pub async fn start(server: &Server, cx: &Cx, _: Nothing) -> Result<Start, ApiError> {
    let (site, me) = (cx.site(server)?, cx.account()?);
    let (host, who) = (site.host().to_string(), me.clone());
    let (account, have) = server
        .accounts
        .read(move |tx| {
            room(tx, &who)?;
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
    let passkey = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        room(tx, &me)?;
        let id = store::add_passkey(tx, me.id, &new, now)?;
        opening.open(tx, out, me.id, Some(id))?;
        let with = With::Session(OpenSession { passkey: Some(id), ..was });
        own(tx, &SignedIn { with, ..me }, Some(&new.host), id)
    });
    let passkey = passkey.await?;
    cx.browser.keep(&session);
    if let Some(question) = question {
        did(Place::Server(server.clone()), cx, &question, &passkey).await;
    }
    Ok(passkey)
}

pub async fn list(server: &Server, cx: &Cx, _: Nothing) -> Result<List<Passkey>, ApiError> {
    let (me, here) = (cx.account()?.clone(), here(server, cx));
    let items = server.accounts.read(move |tx| store::passkeys(tx, &me, here.as_deref())).await?;
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn update(server: &Server, cx: &Cx, input: UpdatePasskey) -> Result<Passkey, ApiError> {
    let (me, here, id) = (cx.account()?.clone(), here(server, cx), input.passkey_id);
    let now = server.clock.now();
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let renamed = server.accounts.write(move |tx, _| {
        still_there(tx, &me, now)?;
        own(tx, &me, here.as_deref(), id)?;
        store::rename_passkey(tx, id, &name)?;
        own(tx, &me, here.as_deref(), id)
    });
    Ok(renamed.await?)
}

pub async fn delete(server: &Server, cx: &Cx, input: DeletePasskey) -> Result<Done, ApiError> {
    let me = cx.account()?.clone();
    let (here, id, now) = (here(server, cx), input.passkey_id, server.clock.now());
    let removed = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        removable(tx, &me, here.as_deref(), id)?;
        store::remove_passkey(tx, id)?;
        only_here(tx, out, &me)?;
        Ok(Done {})
    });
    let removed = removed.await?;
    push::end_old(server).await;
    Ok(removed)
}

/// The passkey with this id, when another one that works here is left without it.
fn removable(tx: &Transaction, me: &SignedIn, here: Option<&str>, id: i64) -> store::Result<Passkey> {
    let passkey = own(tx, me, here, id)?;
    if !store::passkeys(tx, me, here)?.iter().any(|one| one.id != id && one.works_here) {
        let text = "This is your last passkey here. Add another one first.";
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(passkey)
}

pub mod asks {
    use super::*;
    use crate::ops::question::Asked;

    pub async fn create(server: &Server, cx: &Cx, input: CreatePasskey) -> Result<Asked, ApiError> {
        let me = cx.account()?.clone();
        let name = input.name.as_deref().map(text::name).transpose().map_err(|e| e.at("name"))?;
        let lines = name.iter().map(|name| text::quoted(name)).collect();
        server.accounts.read(move |tx| room(tx, &me)).await?;
        Ok(Asked::new(CreatePasskey { name, ..input }, Some(lines))?)
    }

    pub async fn delete(server: &Server, cx: &Cx, input: DeletePasskey) -> Result<Asked, ApiError> {
        let (me, here) = (cx.account()?.clone(), here(server, cx));
        let asked = server.accounts.read(move |tx| {
            let passkey = removable(tx, &me, here.as_deref(), input.passkey_id)?;
            let line = format!("{}. {ENDS}", text::quoted(&passkey.name));
            Asked::new(input, Some(vec![line]))
        });
        Ok(asked.await?)
    }
}

/// What [`only_here`] does, for whoever has to say yes to it.
pub const ENDS: &str = "It signs you out everywhere but here, and your access tokens of the server end.";

/// For whoever takes away one of their ways in. Whoever had it can have used a link in the same browser, or have made some, for others
/// too when this is a server admin, or tokens: what a session was opened with first is not kept, so all others end.
pub fn only_here(tx: &Transaction, out: &mut store::Out, me: &SignedIn) -> store::Result<()> {
    store::end_other_sessions(tx, me.id, me.session()?.id)?;
    store::remove_sign_in_links_of(tx, me.id)?;
    store::remove_account_tokens(tx, me.id)?;
    out.check.push(me.id);
    Ok(())
}

/// The host name that was asked, when passkeys work there. For a program it is that of the page where a person says yes.
pub fn here(server: &Server, cx: &Cx) -> Option<String> {
    let is_program = cx.asks.account.as_ref().is_some_and(|me| me.token().is_some());
    let site = if is_program { server.sites().first() } else { cx.browser.site.as_ref() };
    site.map(|site| site.host().to_string())
}

/// The passkey with this id, if it is theirs.
fn own(tx: &Transaction, me: &SignedIn, here: Option<&str>, id: i64) -> store::Result<Passkey> {
    let all = store::passkeys(tx, me, here)?;
    let none = || ApiError::new(ErrorCode::NotFound, "You have no such passkey.");
    Ok(all.into_iter().find(|one| one.id == id).ok_or_else(none)?)
}

/// Whether they can have one more.
fn room(tx: &Transaction, me: &SignedIn) -> store::Result<()> {
    if store::passkeys(tx, me, None)?.len() >= MOST as usize {
        let text = format!("You have {MOST} passkeys already. Remove one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}
