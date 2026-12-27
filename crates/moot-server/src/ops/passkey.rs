use moot_api::{
    ApiError, CreatePasskey, DeletePasskey, Done, ErrorCode, FinishPasskey, List, Nothing, Passkey, Start,
    UpdatePasskey,
};

use super::Cx;
use crate::auth::{self, Opening, SignedIn, still_there};
use crate::passkeys::{self, What, Whose};
use crate::store::{self, Transaction};
use crate::{Server, push, text};

/// How many one account has.
const MOST: u32 = 20;

/// Only a browser can make one, on the page that says so.
pub async fn create(server: &Server, cx: &Cx, input: CreatePasskey) -> Result<Passkey, ApiError> {
    let me = cx.account()?.clone();
    input.name.as_deref().map(text::name).transpose().map_err(|e| e.at("name"))?;
    server.accounts.read(move |tx| room(tx, &me)).await?;
    Err(account_page(server, cx).await?)
}

/// Where the account of whoever asks is looked after: in the settings of a workspace that they are in, the first by its address. Who
/// is in none has it at `/`.
pub async fn account_page(server: &Server, cx: &Cx) -> Result<ApiError, ApiError> {
    let id = cx.account()?.id;
    let places = server.accounts.read(move |tx| store::workspaces_of(tx, id)).await?;
    let all = server.workspaces().into_iter().filter(|app| places.contains(&app.id));
    let first = all.map(|app| app.address.to_string()).min();
    Ok(cx.in_the_web_app(&first.map_or("/".into(), |address| format!("/{address}/settings/account"))))
}

pub async fn start(server: &Server, cx: &Cx, _: Nothing) -> Result<Start, ApiError> {
    let (site, me) = (cx.site(server)?, auth::fresh(server, cx).await?);
    let (host, who) = (site.host().to_string(), me.clone());
    let (account, have) = server
        .accounts
        .read(move |tx| {
            room(tx, &who)?;
            Ok((store::account(tx, who.id)?, store::credential_ids(tx, who.id, &host)?))
        })
        .await?;
    let (options, made) = passkeys::ask_for_new(site, &me.uid, &account.handle, &account.name, have)?;
    let what = What::Another { session: me.session, made };
    Ok(Start { attempt: server.attempts.add(Whose::of(cx), site, what, server.clock.now())?, options })
}

pub async fn finish(server: &Server, cx: &Cx, input: FinishPasskey) -> Result<Passkey, ApiError> {
    let (site, me) = (cx.site(server)?, cx.account()?.clone());
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    passkeys::check_size(&input.credential)?;
    let now = server.clock.now();
    let made = match server.attempts.take(&input.attempt, site, now)? {
        What::Another { session, made } if session == me.session => made,
        _ => return Err(passkeys::too_late()),
    };
    let new = passkeys::new_one(site, &made, input.credential, name)?;
    let (session, opening) = Opening::of(server, cx)?;
    let passkey = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        room(tx, &me)?;
        let id = store::add_passkey(tx, me.id, &new, now)?;
        opening.open(tx, out, me.id, Some(id))?;
        own(tx, &SignedIn { passkey: Some(id), ..me }, Some(&new.host), id)
    });
    let passkey = passkey.await?;
    cx.browser.keep(&session);
    Ok(passkey)
}

pub async fn list(server: &Server, cx: &Cx, _: Nothing) -> Result<List<Passkey>, ApiError> {
    let (me, here) = (cx.account()?.clone(), here(cx));
    let items = server.accounts.read(move |tx| store::passkeys(tx, &me, here.as_deref())).await?;
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub async fn update(server: &Server, cx: &Cx, input: UpdatePasskey) -> Result<Passkey, ApiError> {
    let (me, here, id) = (cx.account()?.clone(), here(cx), input.passkey_id);
    let name = text::name(&input.name).map_err(|e| e.at("name"))?;
    let renamed = server.accounts.write(move |tx, _| {
        own(tx, &me, here.as_deref(), id)?;
        store::rename_passkey(tx, id, &name)?;
        own(tx, &me, here.as_deref(), id)
    });
    Ok(renamed.await?)
}

pub async fn delete(server: &Server, cx: &Cx, input: DeletePasskey) -> Result<Done, ApiError> {
    let me = auth::fresh(server, cx).await?.clone();
    let (here, id, now) = (here(cx), input.passkey_id, server.clock.now());
    let removed = server.accounts.write(move |tx, out| {
        still_there(tx, &me, now)?;
        own(tx, &me, here.as_deref(), id)?;
        if !store::passkeys(tx, &me, here.as_deref())?.iter().any(|one| one.id != id && one.works_here) {
            let text = "This is your last passkey here. Add another one first.";
            return Err(ApiError::new(ErrorCode::Conflict, text).into());
        }
        store::remove_passkey(tx, id)?;
        only_here(tx, out, &me)?;
        Ok(Done {})
    });
    let removed = removed.await?;
    push::end_old(server).await;
    Ok(removed)
}

/// For whoever takes away one of their ways in. Whoever had it can have used a link in the same browser, or have made some, for others
/// too when this is a server admin: what a session was opened with first is not kept, so all others end.
pub fn only_here(tx: &Transaction, out: &mut store::Out, me: &SignedIn) -> store::Result<()> {
    store::end_other_sessions(tx, me.id, me.session)?;
    store::remove_sign_in_links_of(tx, me.id)?;
    out.check.push(me.id);
    Ok(())
}

/// The host name that was asked, when passkeys work there.
pub fn here(cx: &Cx) -> Option<String> {
    cx.browser.site.as_ref().map(|site| site.host().to_string())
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
