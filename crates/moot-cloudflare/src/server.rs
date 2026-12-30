//! The directory owns admission and the cross-object turn. Each await is outside a transaction.
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{
    AccountShown, ApiError, CreateWorkspace, DID_NOT_WORK, ErrorBody, ErrorCode, InviteLink, Limit, MyWorkspace,
    RestoreWorkspace, Scope, Time, Who,
};
use moot_server::identity::{self, Asks, SignedIn, With};
#[cfg(feature = "worker-checks")]
use moot_server::log::{CredentialCall, CredentialEvent};
use moot_server::store::{
    self, AddressLimit, Kind, Store,
    lifecycle::{self, Entry, Key, Projection},
};
use moot_server::{ActionPage, Clock, access, directory, input, membership::Person, row, secrets};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

use crate::{
    Database,
    workspace::{Command, Names, Principal},
};

type Result<T> = std::result::Result<T, ApiError>;
pub(super) fn unavailable() -> ApiError {
    ApiError::new(ErrorCode::Unavailable, DID_NOT_WORK)
}
pub(super) fn json(value: impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| unavailable())
}

/// Constructed by the entry point after reading a bounded body. No identity fields or object ids.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    site: String,
    workspace: Option<String>,
    op: String,
    authorization: Option<String>,
    cookie: Option<String>,
    origin: Option<String>,
    fetch_site: Option<String>,
    content_type: Option<String>,
    address: Option<String>,
    body: Option<String>,
    #[serde(default)]
    oversized: bool,
}

/// The entry sends an empty string for a complete empty body, no string for an interrupted one.
pub(super) fn operation_input(content_type: Option<&str>, body: Option<&str>, oversized: bool) -> Result<Value> {
    if oversized {
        return Err(input::too_large());
    }
    input::json(content_type, body.ok_or_else(input::broke_off)?.as_bytes())
}

impl Request {
    fn bearer(&self) -> Option<&str> {
        let value = self.authorization.as_deref()?;
        let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
        scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
    }

    fn address(&self) -> IpAddr {
        let address = self.address.as_deref().and_then(|s| s.parse().ok()).unwrap_or(Ipv4Addr::UNSPECIFIED.into());
        identity::address_group(address)
    }

    fn session(&self) -> Result<Option<&str>> {
        let cookie = self
            .cookie
            .as_deref()
            .into_iter()
            .flat_map(|header| header.split(';'))
            .find_map(|pair| pair.trim().strip_prefix("__Host-moot_session="));
        if cookie.is_some()
            && (self.origin.is_none() && self.fetch_site.is_none()
                || self.origin.as_ref().is_some_and(|origin| origin != &self.site)
                || self.fetch_site.as_deref().is_some_and(|site| site != "same-origin"))
        {
            return Err(ApiError::new(ErrorCode::Forbidden, "This request came from another site."));
        }
        Ok(cookie)
    }
}

#[cfg(feature = "worker-checks")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckRequest {
    number: moot_api::Number,
    cli: bool,
    http: bool,
    producers: bool,
    admission: Option<[Time; 2]>,
}

#[cfg(feature = "worker-checks")]
struct CheckLog {
    producers: bool,
    call: Option<CredentialCall>,
    context: Option<moot_server::log::HttpContext>,
    number: moot_api::Number,
    base: moot_server::log::Policy,
    run: Option<store::LogRun>,
    cli: bool,
    inspect: Function,
    measure: Option<Function>,
    sources: Vec<moot_api::SettingSource>,
    admission: Option<[Time; 2]>,
}

#[cfg(feature = "worker-checks")]
mod check;
#[cfg(feature = "worker-checks")]
mod producers;

enum Admitted {
    Done(Value),
    #[cfg(feature = "worker-checks")]
    Files(Box<check::Plan>),
}

struct Server {
    db: Rc<Store>,
    binding: Function,
    #[cfg(feature = "worker-checks")]
    log: Option<CheckLog>,
}

impl Server {
    /// A rejected RPC may still have committed. Never translate it into a negative probe.
    async fn call<T: DeserializeOwned>(&self, key: &Key, command: Command) -> Result<T> {
        let body = serde_json::to_string(&(key, command)).map_err(|_| unavailable())?;
        let sent = self
            .binding
            .call2(&JsValue::UNDEFINED, &key.id.to_string().into(), &body.into())
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| unavailable())?;
        let reply = JsFuture::from(sent).await.map_err(|_| unavailable())?.as_string().ok_or_else(unavailable)?;
        serde_json::from_str::<Result<T>>(&reply).map_err(|_| unavailable())?
    }

    fn identify(&self, request: &Request, now: Time) -> Result<(Asks, Option<AddressLimit>)> {
        let (account, supplied) = if let Some(token) = request.bearer() {
            if request.workspace.is_some() {
                // Only Workspace can say whether this key works, even for a missing address.
                return Ok((Asks::default(), None));
            }
            let page = format!("{}{}", request.site, identity::ACCOUNT_TOKENS);
            let me = self.db.read(|tx| store::account_of_token(tx, Some(page.into()), &secrets::hash(token), now))?;
            (me, Some(AddressLimit::WrongToken))
        } else {
            match request.session() {
                Err(error) => {
                    self.db.charge_address(AddressLimit::WrongSite, request.address(), now)?;
                    return Err(error);
                }
                Ok(Some(value)) => {
                    let me = self.db.read(|tx| store::session(tx, &secrets::hash(value), now))?;
                    (me, Some(AddressLimit::WrongSession))
                }
                Ok(None) => (None, None),
            }
        };
        let wrong = if account.is_none() { supplied } else { None };
        Ok((Asks { account, caller: None }, wrong))
    }

    fn wrong_key(&self, kind: AddressLimit, address: IpAddr, now: Time) -> Result<()> {
        let charged = self.db.charge_address(kind, address, now);
        #[cfg(feature = "worker-checks")]
        match kind {
            AddressLimit::WrongToken => self.credential(CredentialEvent::BadToken),
            AddressLimit::WrongSession => self.credential(CredentialEvent::BadSession),
            AddressLimit::WrongSite | AddressLimit::Anonymous => {}
        }
        charged.map_err(Into::into)
    }

    fn touch(&self, asks: &Asks) {
        let now = Clock.now();
        if let Some(me) = &asks.account {
            let before = Time(now.0 - identity::HOUR);
            if me.used_at.is_none_or(|at| at.0 <= before.0) {
                let _used = self.db.write(
                    |tx, _| match &me.with {
                        With::Session(session) => store::use_session(tx, session.id, now, before).map(drop),
                        With::Token(_) => store::use_account_token(tx, &me.hash, now, before),
                    },
                    |_| {},
                );
                #[cfg(feature = "worker-checks")]
                if _used.is_err() {
                    self.credential(match me.with {
                        With::Session(_) => CredentialEvent::SessionNotNoted,
                        With::Token(_) => CredentialEvent::ServerTokenNotNoted,
                    });
                }
            }
        }
    }

    fn names(&self) -> Result<Names> {
        Ok(self.db.read(|tx| store::handles(tx, Clock.now()))?.into())
    }

    async fn reconcile(&self, key: &Key, closed: bool) -> Result<Projection> {
        self.call(key, Command::Reconcile { closed, names: self.names()? }).await
    }

    /// Both normal publication and alarm repair follow this path. Never release an uncertain reservation.
    async fn sync(&self, one: &Entry) -> Result<()> {
        let key = &one.key;
        if !one.ready {
            if !self.call::<bool>(key, Command::Probe).await? {
                let owner = self.db.read(|tx| lifecycle::owner(tx, key))?;
                self.call::<()>(key, Command::Initialize { owner, name: one.name.clone() }).await?;
            }
        } else {
            let closed = one.deleted.is_some();
            let copy = self.call::<Option<Projection>>(key, Command::Advance { closed }).await?;
            if closed {
                let projection = copy.ok_or_else(unavailable)?;
                self.db.write(|tx, _| lifecycle::copy_memberships(tx, key, &projection), |_| {})?;
                return Ok(());
            }
        }
        let projection = self.reconcile(key, false).await?;
        self.db.write(|tx, out| lifecycle::project(tx, out, key, &projection), |_| {})?;
        Ok(())
    }

    async fn repair(&self, prearm: Option<Function>) -> Result<Option<Time>> {
        let now = Clock.now();
        let (floor, pending, correction) = self.db.write(
            |tx, _| {
                let correction = lifecycle::cleanup(tx, now)?;
                let floor = lifecycle::heartbeat(tx, now)?;
                Ok((floor, lifecycle::repair_batch(tx, now, floor)?, correction))
            },
            |_| {},
        )?;
        // The batch is committed. A failed or interrupted probe must not strand its next wake.
        if !pending.is_empty()
            && let (Some(at), Some(arm)) = (correction, prearm)
        {
            let armed = arm
                .call1(&JsValue::UNDEFINED, &(at.0 as f64).into())
                .and_then(JsCast::dyn_into::<Promise>)
                .map_err(|_| unavailable())?;
            JsFuture::from(armed).await.map_err(|_| unavailable())?;
        }
        let mut failed = false;
        for one in pending {
            self.db.write(|tx, _| lifecycle::attempting(tx, one.key.id), |_| {})?;
            // One unavailable workspace must not prevent the others from recovering.
            if self.repair_one(one, now, floor).await.is_err() {
                failed = true;
            }
        }
        if failed {
            return Err(unavailable());
        }
        let next = self.db.read(|tx| lifecycle::next_wake(tx, now, floor))?;
        Ok(next.into_iter().chain(correction).min())
    }

    async fn repair_one(&self, one: Entry, now: Time, floor: Time) -> Result<()> {
        if !one.ready || one.dirty {
            self.sync(&one).await?;
        }
        let key = &one.key;
        if one.deleted.is_some() && self.db.write(|tx, _| lifecycle::begin_purge(tx, key, now, floor), |_| {})? {
            if !one.files_gone {
                self.call::<()>(key, Command::VerifyPurge).await?;
                self.db.write(|tx, _| lifecycle::files_removed(tx, key), |_| {})?;
            }
            self.call::<()>(key, Command::Forget).await?;
            self.db.write(|tx, _| lifecycle::finish_purge(tx, key), |_| {})?;
        }
        Ok(())
    }

    async fn mine(&self, me: &SignedIn, floor: Time) -> Result<AccountShown> {
        let (mut shown, keys) = self.db.read(|tx| {
            let candidates = store::workspaces_of(tx, me.id)?;
            let mut keys = Vec::new();
            for place in store::workspaces(tx)? {
                if candidates.contains(&place.id)
                    && let Some(key) = lifecycle::route(tx, &place.address)?
                {
                    keys.push(key);
                }
            }
            Ok((
                AccountShown {
                    account: store::account(tx, me.id)?,
                    connected: false,
                    server_wrong: None,
                    sign_in_links: store::links_made(tx, me.id, Clock.now())?,
                    workspaces: store::deleted_workspaces_of(tx, me.id, floor)?,
                },
                keys,
            ))
        })?;
        for key in keys {
            shown.workspaces.extend(self.call::<Option<MyWorkspace>>(&key, Command::Mine(me.uid)).await?);
        }
        shown.workspaces = directory::by_name(shown.workspaces, |one| (&one.name, one.id)).items;
        Ok(shown)
    }

    async fn invite(&self, url: &str, site: &str, asks: &Asks, join: bool) -> Result<Value> {
        let (_, address, secret) = directory::invite_link(Some(site), None, url)?;
        let hash = secrets::hash(&secret);
        let key = self.db.read(|tx| lifecycle::route(tx, &address.to_lowercase()))?.unwrap_or_else(Key::nowhere);
        if !join || key.id == 0 {
            let uid = asks.account.as_ref().map(|me| me.uid);
            return self.call(&key, Command::Invite { hash, uid }).await;
        }
        let me = asks.account()?;
        let person = self.db.write(
            |tx, _| {
                identity::still_there(tx, me, Clock.now())?;
                lifecycle::mark(tx, &key, true)?;
                Ok(Person::of(&store::account(tx, me.id)?, me.uid))
            },
            |_| {},
        )?;
        let (joined, projection): (MyWorkspace, Projection) =
            self.call(&key, Command::Join { hash, person, names: self.names()? }).await?;
        // A confirmed join is final even if copying the directory fails. A full projection also
        // repairs any earlier join whose reply was lost. On storage failure dirty stays set.
        let copy = self.db.write(
            |tx, out| {
                if !lifecycle::current(tx, &key)?.active() {
                    return Err(identity::no_workspace().into());
                }
                lifecycle::project(tx, out, &key, &projection)
            },
            |_| {},
        );
        if let Err(store::Error::Api(error)) = copy {
            return Err(error);
        }
        json(joined)
    }

    async fn delete(&self, address: &str, me: &SignedIn, actor: store::Actor) -> Result<Value> {
        let now = Clock.now();
        let (one, changed, floor) = self.db.write(
            |tx, out| {
                let floor = lifecycle::heartbeat(tx, now)?;
                let (one, changed) = directory::delete(tx, out, me, actor, address, now, floor)?;
                let entry = if changed {
                    let key = lifecycle::transition(tx, one.id)?;
                    lifecycle::current(tx, &key)?
                } else {
                    lifecycle::by_id(tx, one.id)?
                };
                Ok((one, entry.dirty.then_some(entry), floor))
            },
            |_| {},
        )?;
        if let Some(entry) = changed {
            self.sync(&entry).await?;
            // Closing may also have recovered an earlier join whose reply was lost.
            return json(self.db.read(|tx| directory::there(tx, address, floor))?);
        }
        json(one)
    }

    async fn request(&mut self, request: Request, approved: bool) -> Result<Admitted> {
        let (site, workspace) = (request.site.clone(), request.workspace.clone());
        self.admit(request, approved).await.map_err(|e| identity::way_in(e, Some(site), workspace.as_deref()))
    }

    async fn admit(&mut self, request: Request, approved: bool) -> Result<Admitted> {
        let op = row::find(&request.op).ok_or_else(|| row::no_operation(&request.op))?;
        let now = Clock.now();
        let (asks, wrong) = self.identify(&request, now)?;
        if (op.scope == Scope::Workspace) != request.workspace.is_some() {
            return Err(row::elsewhere(&op));
        }
        #[cfg(feature = "worker-checks")]
        self.begin_producers(op.id, request.bearer().is_some(), now);
        // A public call needs no key. A protected one without a key always gets its 401.
        if op.who != Who::Anyone
            && let Some(kind) = wrong
        {
            self.wrong_key(kind, request.address(), now)?;
        } else if op.who == Who::Anyone && op.limit == Limit::Others && asks.account.is_none() {
            self.db.charge_address(AddressLimit::Anonymous, request.address(), now)?;
        } else {
            // One ordinary session across all workspaces, including missing addresses.
            self.db.charge(&asks, op.limit, now)?;
        }
        if let Some(address) = &request.workspace {
            let principal = if let Some(token) = request.bearer() {
                Principal::Bearer(secrets::hash(token))
            } else {
                let me = asks.account()?;
                Principal::Session { uid: me.uid, id: me.session()?.id, used_at: me.used_at }
            };
            let key = self.db.read(|tx| lifecycle::route(tx, &address.to_lowercase()))?.unwrap_or_else(Key::nowhere);
            let from = request.address();
            let bearer = matches!(principal, Principal::Bearer(_));
            let command = Command::Call {
                principal,
                site: request.site,
                op: request.op,
                content_type: request.content_type,
                body: request.body,
                oversized: request.oversized,
            };
            #[cfg(feature = "worker-checks")]
            let answer = self.call::<(i64, Result<Value>, Value, bool)>(&key, command).await.map(
                |(user, answer, wait, not_noted)| {
                    // No workspace context on a failed lookup, failed handoff or missing membership.
                    if let Some(check) = self.log.as_mut() {
                        if let Some(context) = check.context.as_mut() {
                            context.workspace = Some(key.id);
                            context.user = Some(user);
                        }
                        if let Some(call) = &mut check.call {
                            call.member = Some((key.id, user));
                        }
                        // The inner answer is final, even on a handler refusal or a failed timing write.
                        if let (Some(run), Some([received, admitted]), Some(workspace_wait_ms)) =
                            (&check.run, check.admission, wait.as_i64())
                        {
                            let timing = store::Timing { received, admitted, finished: Clock.now(), workspace_wait_ms };
                            let _ = run.record_timing(&self.db, &key, &op, timing);
                        }
                    }
                    if bearer && not_noted {
                        self.credential(CredentialEvent::TokenNotNoted);
                    }
                    answer
                },
            );
            #[cfg(not(feature = "worker-checks"))]
            let answer = self.call::<Result<Value>>(&key, command).await;
            // The outer 401 is a failed lookup. Never count an admitted handler's own error.
            if bearer && op.who != Who::Anyone && matches!(&answer, Err(e) if e.code == ErrorCode::Unauthorized) {
                self.wrong_key(AddressLimit::WrongToken, from, Clock.now())?;
            }
            // A missing workspace or membership has no user bucket. Only a lookup refusal
            // falls back to the session, never a handler's own not_found response.
            if matches!(op.limit, Limit::Messages | Limit::Searches)
                && matches!(&answer, Err(e) if e.code == ErrorCode::NotFound)
            {
                self.db.charge(&asks, Limit::Others, Clock.now())?;
            }
            let answer = answer?;
            self.touch(&asks);
            return answer.map(Admitted::Done);
        }
        #[cfg(feature = "worker-checks")]
        if let Some(check) = self.log.as_mut() {
            let account = asks.account.as_ref().map(|me| me.id);
            if let Some(context) = &mut check.context {
                context.account = account;
            }
            if let Some(call) = &mut check.call {
                call.account = account;
            }
        }
        let body = operation_input(request.content_type.as_deref(), request.body.as_deref(), request.oversized);
        access::admit(&asks, op.who).map_err(|mut e| {
            if op.id == "invite.join" {
                e.open_url = body
                    .as_ref()
                    .ok()
                    .and_then(|v| v["url"].as_str())
                    .and_then(|url| directory::invite_link(Some(&request.site), None, url).ok())
                    .map(|(url, ..)| String::from(url).into());
            }
            e
        })?;
        access::key_opens(&asks, &op, body.as_ref().ok())?;
        let input = Value::Object(input::fields(&op, body?)?);
        #[cfg(feature = "worker-checks")]
        if op.id == "server.check" {
            let answer = self.check(asks.account()?, request.site).await;
            if !matches!(answer, Ok(Admitted::Files(_))) {
                self.touch(&asks);
            }
            return answer;
        }
        let answer = self.handle(&asks, op, input, &request.site, approved).await;
        self.touch(&asks);
        answer.map(Admitted::Done)
    }

    async fn handle(&mut self, asks: &Asks, op: row::Row, input: Value, site: &str, approved: bool) -> Result<Value> {
        let now = Clock.now();
        // Never run an approval-only operation until its passkey step has succeeded.
        if op.needs_a_person() && !approved {
            return Err(ApiError::new(ErrorCode::NeedsPerson, "A person must approve this in the browser."));
        }
        let actor = || asks.actor(op.id, op.noting().ok_or_else(unavailable)?, None);
        match op.id {
            // These are private until all problem producers feed the same history.
            #[cfg(feature = "worker-checks")]
            "server.set_log" => {
                let check = self.log.as_mut().ok_or_else(unavailable)?;
                let me = asks.account()?;
                let change = moot_server::LogChange::of(&input::read(input)?).map_err(|mut error| {
                    if error.field.as_deref() == Some("log") {
                        error.message =
                            "Write error, warn, info or debug, optionally for a part like http=debug.".into();
                    }
                    error
                })?;
                let run = check.run.as_mut().ok_or_else(unavailable)?;
                let effective = run.change(&self.db, me, actor()?, &change, check.base, now).map_err(check_error)?;
                let how = crate::asked_how(me.token().is_some(), check.cli);
                let changed = moot_server::log::event::server::log_changed {
                    account: me.id,
                    minutes: change.minutes(),
                    action: None,
                };
                if let Some(line) = changed.line(now, run.effective(check.base, now).levels, check.number, how) {
                    let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
                }
                json(effective)
            }
            #[cfg(feature = "worker-checks")]
            "client.report" => {
                let check = self.log.as_ref().ok_or_else(unavailable)?;
                // An ordinary Cargo check need not have a UI. Never treat its absence as an old tab.
                if !ASSETS.contains(&"/index.html") || !ASSETS.iter().any(|name| moot_server::report::entry(name)) {
                    return Err(unavailable());
                }
                let me = asks.account()?;
                let failure = moot_server::report::checked(me, input::read(input)?, asset)?;
                self.db.charge_report(me, now)?;
                if let Some(run) = &check.run {
                    let record = failure.report(now, run.effective(check.base, now).levels, me.id, check.number);
                    if let Ok(retained) = self.db.record_report(record, check.number, now)
                        && let Ok(line) = serde_json::to_string(&retained)
                    {
                        let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
                    }
                }
                json(moot_api::Done {})
            }
            #[cfg(feature = "worker-checks")]
            "server.list_problems" if self.log.as_ref().is_some_and(|check| check.run.is_some()) => {
                let page = moot_server::ProblemPage::of(input::read(input)?)?;
                let me = asks.account()?;
                json(self.db.read(|tx| page.server(tx, me, now, || store::problems(tx)))?)
            }
            "server.list_actions" => {
                let page = ActionPage::of(input::read(input)?)?;
                let me = asks.account()?;
                json(self.db.read(|tx| page.server(tx, me, now))?)
            }
            "workspace.create" => {
                let (name, address) = directory::details(&input::read::<CreateWorkspace>(input)?)?;
                let (me, actor) = (asks.account()?, actor()?);
                let made = self.db.write(
                    |tx, _| {
                        directory::still_admin(tx, me, now)?;
                        lifecycle::reserve(tx, me.id, &name, &address, now, Some(actor))
                    },
                    |_| {},
                )?;
                self.sync(&made).await?;
                json(self.db.read(|tx| directory::there(tx, &address, now))?)
            }
            "workspace.list" => {
                let floor = self.db.write(|tx, _| lifecycle::heartbeat(tx, now), |_| {})?;
                let all = self.db.read(|tx| store::all_workspaces(tx, floor))?;
                json(directory::by_name(all, |one| (&one.name, one.id)))
            }
            "workspace.delete" => {
                let which: moot_api::DeleteWorkspace = input::read(input)?;
                self.delete(&which.address, asks.account()?, actor()?).await
            }
            "workspace.restore" => {
                let RestoreWorkspace { address } = input::read(input)?;
                let (me, actor) = (asks.account()?, actor()?);
                let one = self.db.read(|tx| {
                    directory::still_admin(tx, me, now)?;
                    let one = directory::there(tx, &address, now)?;
                    if one.deleted_at.is_some() {
                        directory::room(tx)?;
                    }
                    Ok(one)
                })?;
                let pending = self.db.read(|tx| lifecycle::by_id(tx, one.id))?;
                if pending.purging {
                    return Err(unavailable());
                }
                if one.deleted_at.is_none() {
                    if pending.dirty {
                        self.sync(&pending).await?;
                    }
                    return json(one);
                }
                if pending.dirty {
                    self.sync(&pending).await?;
                }
                let projection = self.reconcile(&pending.key, true).await?;
                let (restored, key) = self.db.write(
                    |tx, out| lifecycle::restore(tx, out, &pending.key, me, actor, Clock.now(), &projection),
                    |_| {},
                )?;
                self.sync(&self.db.read(|tx| lifecycle::current(tx, &key))?).await?;
                json(restored)
            }
            "account.show" => {
                let floor = self.db.write(|tx, _| lifecycle::heartbeat(tx, now), |_| {})?;
                json(self.mine(asks.account()?, floor).await?)
            }
            "invite.join" | "invite.show" => {
                let InviteLink { url } = input::read(input)?;
                self.invite(&url, site, asks, op.id == "invite.join").await
            }
            _ => Err(unavailable()),
        }
    }

    fn reply(self, result: Result<Value>) -> std::result::Result<JsValue, JsValue> {
        #[cfg(feature = "worker-checks")]
        let (extra, context) = self.log.map_or((None, None), |check| {
            let extra = check.run.and_then(|run| run.extra(&self.db, Clock.now()));
            (extra, check.context.and_then(|context| serde_json::to_string(&context).ok()))
        });
        #[cfg(not(feature = "worker-checks"))]
        let (extra, context) = (None, None);
        response(result, extra, context)
    }

    fn dispatch(mut self, message: &str, approved_delete: bool) -> Promise {
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            match request {
                Ok(request) if self.db.kind() == Kind::Server => {
                    let approved = approved_delete && request.op == "workspace.delete";
                    let result = match self.request(request, approved).await {
                        Ok(Admitted::Done(value)) => Ok(value),
                        #[cfg(feature = "worker-checks")]
                        Ok(Admitted::Files(plan)) => return Ok(check::CheckFiles::new(self, *plan).into()),
                        Err(error) => Err(error),
                    };
                    self.reply(result)
                }
                _ => response(Err(unavailable()), None, None),
            }
        })
    }
}

impl Database {
    fn server(&self, binding: Function) -> Server {
        Server {
            db: self.0.clone(),
            binding,
            #[cfg(feature = "worker-checks")]
            log: None,
        }
    }
}

/// Refuse a known operation at the entry point, without calling an object.
#[wasm_bindgen]
pub fn wrong_method(id: &str, workspace: bool) -> std::result::Result<JsValue, JsValue> {
    let Some(op) = row::find(id) else { return Ok(JsValue::NULL) };
    let error = if (op.scope == Scope::Workspace) == workspace { row::not_with_post(&op) } else { row::elsewhere(&op) };
    response(Err(error), None, None)
}

fn response(
    result: Result<Value>,
    extra: Option<(String, String, Time)>,
    context: Option<String>,
) -> std::result::Result<JsValue, JsValue> {
    // Keep successful bodies opaque in JS: event integers need not fit in a Number.
    let (status, body) = match result {
        Ok(value) => (200, serde_json::to_string(&value)),
        Err(error) => (error.code.status(), serde_json::to_string(&ErrorBody { error })),
    };
    body.and_then(|body| match (extra, context) {
        (extra, Some(context)) => serde_json::to_string(&(status, body, extra, context)),
        (Some(extra), None) => serde_json::to_string(&(status, body, extra)),
        (None, None) => serde_json::to_string(&(status, body)),
    })
    .map(JsValue::from)
    .map_err(|_| JsValue::UNDEFINED)
}

#[wasm_bindgen]
impl Database {
    pub fn request(&self, message: &str, binding: Function) -> Promise {
        self.server(binding).dispatch(message, false)
    }

    /// Private workerd sink. Neither the record nor its grouping key goes in the response.
    #[cfg(feature = "worker-checks")]
    pub fn check_report(
        &self,
        message: &str,
        binding: Function,
        metadata: &str,
        env: &JsValue,
        inspect: Function,
        measure: Option<Function>,
    ) -> Promise {
        let mut server = self.server(binding);
        let version = deployment(env);
        let run = self.0.log_run(version, Clock.now()).ok().flatten();
        let mut sources = Vec::new();
        let settings = moot_server::settings::Config::read_with_sources(
            |name| crate::binding(env, name),
            |name, source| {
                if measure.is_some() {
                    sources.push(moot_api::SettingSource { name: name.into(), source });
                }
            },
        );
        if let (Ok(CheckRequest { number, cli, http, producers, admission }), Ok(settings)) =
            (serde_json::from_str(metadata), settings)
        {
            let base = moot_server::log::Policy { levels: settings.log, slow: settings.log_slow };
            let context = run.as_ref().filter(|_| http).map(store::LogRun::http_context);
            server.log = Some(CheckLog {
                number,
                base,
                run,
                inspect,
                cli,
                context,
                measure,
                sources,
                admission,
                producers,
                call: None,
            });
        }
        server.dispatch(message, false)
    }

    /// A positive decision lets the entry emit its filtered individual line. None means no commit.
    #[cfg(feature = "worker-checks")]
    pub fn check_http(&self, observation: &str, env: &JsValue) -> Option<bool> {
        let observation = serde_json::from_str(observation).ok()?;
        self.0.record_http(observation, deployment(env)?, Clock.now()).ok()
    }

    /// Publish only once the entire batch has committed. A failed sink never replays a batch.
    #[cfg(feature = "worker-checks")]
    pub fn check_due(&self, env: &JsValue, inspect: Function) -> std::result::Result<Option<f64>, JsValue> {
        let now = Clock.now();
        let Some(run) = self.0.log_run(deployment(env), now).map_err(|_| JsValue::UNDEFINED)? else {
            // No trusted deployment: no override or counts. Retry on the next turn, not an idle polling loop.
            return Ok(None);
        };
        let (lines, next) =
            self.0.due_reports(now, ASSETS).unwrap_or_else(|_| (Vec::new(), Some(Time(now.0 + 60_000))));
        for line in lines {
            let _ = inspect.call1(&JsValue::UNDEFINED, &line.into());
        }
        Ok(next.into_iter().chain(run.expires()).min().map(|time| time.0 as f64))
    }

    /// Local tests start at the approval boundary. No request parameter can supply approval.
    #[cfg(feature = "worker-checks")]
    pub fn approved_delete(&self, message: &str, binding: Function) -> Promise {
        self.server(binding).dispatch(message, true)
    }

    pub fn repair(&self, binding: Function, prearm: Option<Function>) -> Promise {
        let server = self.server(binding);
        future_to_promise(async move {
            if server.db.kind() != Kind::Server {
                return Err(JsValue::UNDEFINED);
            }
            let next = server.repair(prearm).await.map_err(|_| JsValue::UNDEFINED)?;
            Ok(next.map_or(JsValue::NULL, |at| JsValue::from_f64(at.0 as f64)))
        })
    }
}

#[cfg(feature = "worker-checks")]
fn check_error(error: store::Error) -> ApiError {
    match error {
        store::Error::Api(error) => error,
        _ => unavailable(),
    }
}

/// Only the Server object has authority to identify a restart. No metadata travels in a request.
#[cfg(feature = "worker-checks")]
fn deployment(env: &JsValue) -> Option<[u8; 32]> {
    let version = js_sys::Reflect::get(env, &"VERSION".into()).ok()?;
    let id = js_sys::Reflect::get(&version, &"id".into()).ok()?.as_string()?;
    (id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        }))
    .then(|| secrets::hash(&id))
}

#[cfg(feature = "worker-checks")]
static ASSETS: &[&str] = include!(concat!(env!("OUT_DIR"), "/assets.rs"));

#[cfg(feature = "worker-checks")]
fn asset(path: &str) -> Option<&'static str> {
    ASSETS.iter().copied().find(|&file| file == path)
}

#[cfg(feature = "worker-checks")]
#[wasm_bindgen]
pub fn check_assets() -> js_sys::Array {
    ASSETS.iter().map(|&name| JsValue::from(name)).collect()
}
