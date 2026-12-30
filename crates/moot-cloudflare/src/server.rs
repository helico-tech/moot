//! The directory owns admission and the cross-object turn. Each await is outside a transaction.
mod downloads;
pub(crate) mod stream;
mod uploads;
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
    lifecycle::{self, Entry, Key, Membership, Projection},
};
use moot_server::{
    ActionPage, Clock, access, attachments, directory, input, membership::Person, row, secrets,
    workspace_tokens::Target,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

use crate::{
    Database,
    workspace::{CallResult, Change, Checked, Command, CommitReply, Names, Pending, Principal, Staged, Stream},
};

type Result<T> = std::result::Result<T, ApiError>;
pub(super) fn unavailable() -> ApiError {
    ApiError::new(ErrorCode::Unavailable, DID_NOT_WORK)
}
pub(super) fn json(value: impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| unavailable())
}

#[derive(Clone)]
pub(crate) struct Grant {
    key: Key,
    membership: Membership,
    login: Login,
}

#[derive(Clone, Copy)]
enum Login {
    Session([u8; 32]),
    Bearer([u8; 32]),
}

/// Constructed by the entry point. Raw bytes travel separately, never as part of this message.
#[derive(Clone, Deserialize)]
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
    max_upload: Option<u64>,
    body: Option<String>,
    #[serde(default)]
    oversized: bool,
    bytes: Option<downloads::Bytes>,
    raw: Option<uploads::Headers>,
    #[serde(skip)]
    stream: Option<Box<Stream>>,
    #[serde(skip)]
    checked_workspace: Option<Key>,
}

/// The entry sends an empty string for a complete empty body, no string for an interrupted one.
pub(super) fn operation_input(content_type: Option<&str>, body: Option<&str>, oversized: bool) -> Result<Value> {
    if oversized {
        return Err(input::too_large());
    }
    input::json(content_type, body.ok_or_else(input::broke_off)?.as_bytes())
}

impl Request {
    fn address(&self) -> IpAddr {
        let address = self.address.as_deref().and_then(|s| s.parse().ok()).unwrap_or(Ipv4Addr::UNSPECIFIED.into());
        identity::address_group(address)
    }

    fn login(&self) -> Result<Option<Login>> {
        if let Some(token) = self.bearer() {
            return Ok(Some(Login::Bearer(secrets::hash(token))));
        }
        Ok(self.session()?.map(|value| Login::Session(secrets::hash(value))))
    }

    fn bearer(&self) -> Option<&str> {
        let value = self.authorization.as_deref()?;
        let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
        scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
    }

    fn session(&self) -> Result<Option<&str>> {
        let cookie = self
            .cookie
            .as_deref()
            .into_iter()
            .flat_map(|header| header.split(';'))
            .find_map(|pair| pair.trim().strip_prefix("__Host-moot_session="));
        if self.bytes.is_none()
            && cookie.is_some()
            && (self.origin.is_none() && self.fetch_site.is_none()
                || self.origin.as_ref().is_some_and(|origin| origin != &self.site)
                || self.fetch_site.as_deref().is_some_and(|site| site != "same-origin"))
        {
            return Err(ApiError::new(ErrorCode::Forbidden, "This request came from another site."));
        }
        Ok(cookie)
    }
}

/// Only ids may cross the interruption boundary. Keep the existing membership marker readable.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
enum Departure {
    Member(lifecycle::Membership),
    Token(Target),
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
    pending_timing: Option<(row::Row, i64)>,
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
    active: Option<Function>,
    withdraw: Option<Function>,
    arm: Option<Function>,
    #[cfg(feature = "worker-checks")]
    log: Option<CheckLog>,
}

/// Only a confirmed Workspace seal can authorize a prefix drain. Keep the prearmed retry
/// when any repair failed or the batch still has R2 work outside the directory turn.
#[derive(Default, Serialize)]
struct Repairs {
    failed: bool,
    sealed: Vec<Key>,
    delay: Option<u32>,
}

/// The flag belongs to this publication only, not to the earlier inspection RPC.
type Publication<'a> = (Box<Staged>, &'a mut bool);

impl Server {
    fn new(db: Rc<Store>, binding: Function) -> Self {
        Self {
            db,
            binding,
            active: None,
            withdraw: None,
            arm: None,
            #[cfg(feature = "worker-checks")]
            log: None,
        }
    }

    /// After admission, before the first durable repair marker. Recheck authority after this await.
    async fn arm(&self) -> Result<()> {
        let arm = self.arm.as_ref().ok_or_else(unavailable)?;
        let wake = arm.call0(&JsValue::UNDEFINED).and_then(JsCast::dyn_into::<Promise>).map_err(|_| unavailable())?;
        JsFuture::from(wake).await.map_err(|_| unavailable())?;
        Ok(())
    }

    /// A rejected RPC may still have committed. Never translate it into a negative probe.
    async fn call<T: DeserializeOwned>(&self, key: &Key, command: Command) -> Result<T> {
        self.send(key, command, None).await
    }

    async fn send<T: DeserializeOwned>(&self, key: &Key, command: Command, dispatched: Option<&mut bool>) -> Result<T> {
        let body = serde_json::to_string(&(key, command)).map_err(|_| unavailable())?;
        // Even a throw from the binding can hide a successful commit.
        if let Some(dispatched) = dispatched {
            *dispatched = true;
        }
        let sent = self
            .binding
            .call2(&JsValue::UNDEFINED, &key.id.to_string().into(), &body.into())
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| unavailable())?;
        let reply = JsFuture::from(sent).await.map_err(|_| unavailable())?.as_string().ok_or_else(unavailable)?;
        serde_json::from_str::<Result<T>>(&reply).map_err(|_| unavailable())?
    }

    /// A generation mismatch has the same answer whether the directory or the workspace
    /// first notices it. A bearer must not learn whether the workspace still exists.
    fn changed_workspace(asks: &Asks, keyed: bool) -> ApiError {
        if keyed {
            moot_server::addresses::ended()
        } else if asks.account.is_some() {
            identity::no_workspace()
        } else {
            identity::sign_in_first()
        }
    }

    fn identify(db: &Store, request: &Request, now: Time) -> Result<Asks> {
        let account = if let Some(token) = request.bearer() {
            if request.workspace.is_some() {
                return Ok(Asks::default());
            }
            let page = format!("{}{}", request.site, identity::ACCOUNT_TOKENS);
            db.read(|tx| store::account_of_token(tx, Some(page.into()), &secrets::hash(token), now))?
        } else if let Some(value) = request.session()? {
            db.read(|tx| store::session(tx, &secrets::hash(value), now))?
        } else {
            None
        };
        Ok(Asks { account, caller: None })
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

    async fn repair(&self, deadline: Time) -> Result<Repairs> {
        let now = Clock.now();
        let (floor, pending) = self.db.write(
            |tx, _| {
                let floor = lifecycle::heartbeat(tx, now)?;
                Ok((floor, lifecycle::repair_batch(tx, now, floor)?))
            },
            |_| {},
        )?;
        let in_time = || (now.0..deadline.0).contains(&Clock.now().0);
        let rotate_after = |id| self.db.write(|tx, _| lifecycle::attempting(tx, id), |_| {});
        let mut previous = None;
        let mut repairs = Repairs::default();
        for one in pending {
            if !in_time() {
                repairs.failed = true;
                break;
            }
            let id = one.key.id;
            rotate_after(id)?;
            // One unavailable workspace must not prevent the others from recovering.
            match self.repair_one(one, now, floor).await {
                Ok(Some(key)) => repairs.sealed.push(key),
                Ok(None) => {}
                Err(_) => {
                    repairs.failed = true;
                    // Only the first workspace had the full budget. Give a later timeout first
                    // place next turn. A crash or a full-budget timeout still rotates past it.
                    if !in_time() {
                        if let Some(prior) = previous {
                            rotate_after(prior)?;
                        }
                        break;
                    }
                }
            }
            previous = Some(id);
        }
        if !repairs.failed && repairs.sealed.is_empty() {
            repairs.delay = Some(self.db.read(|tx| lifecycle::next_wake(tx, now, floor))?);
        }
        Ok(repairs)
    }

    async fn repair_one(&self, one: Entry, now: Time, floor: Time) -> Result<Option<Key>> {
        if !one.ready || one.dirty {
            self.sync(&one).await?;
        }
        let key = &one.key;
        if one.deleted.is_some() && self.db.write(|tx, _| lifecycle::begin_purge(tx, key, now, floor), |_| {})? {
            if !one.files_gone {
                self.call::<()>(key, Command::VerifyPurge).await?;
                return Ok(Some(one.key));
            }
            // A retry after files_removed, including a lost Forget reply, needs no listing.
            self.forget(key).await?;
        }
        Ok(None)
    }

    async fn forget(&self, key: &Key) -> Result<()> {
        self.call::<()>(key, Command::Forget).await?;
        self.db.write(|tx, _| lifecycle::finish_purge(tx, key), |_| {})?;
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
        self.arm().await?;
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

    fn still_here(
        tx: &store::Transaction,
        key: &Key,
        asks: &Asks,
        principal: Principal,
        now: Time,
    ) -> store::Result<()> {
        if let Principal::Session { uid, id, .. } = principal {
            let me = asks.account()?;
            let current = store::session(tx, &me.hash, now)?.ok_or_else(identity::sign_in_first)?;
            if current.id != me.id || current.uid != uid || current.session_id() != Some(id) {
                return Err(identity::sign_in_first().into());
            }
        }
        if lifecycle::route(tx, &key.address)?.as_ref() != Some(key) {
            return Err(Self::changed_workspace(asks, false).into());
        }
        Ok(())
    }

    async fn directory_change(
        &self,
        key: &Key,
        asks: &Asks,
        principal: Principal,
        op: row::Row,
        pending: Pending,
    ) -> Result<Value> {
        if pending.operation() != op.id || op.needs_a_person() {
            return Err(unavailable());
        }
        let now = Clock.now();
        self.db.read(|tx| Self::still_here(tx, key, asks, principal, now))?;
        let departure = pending.departure();
        if departure.is_some() && matches!(principal, Principal::Session { .. }) {
            self.db.charge_destroys(asks, now)?;
        }
        enum Copy {
            Name(String),
            Membership(store::Uid, bool),
        }
        let mut of_an_account = false;
        let copy = match &pending.change {
            Change::Profile(profile) => {
                if let Some(handle) = &profile.update.handle {
                    of_an_account = !self.db.read(|tx| store::handle_is_free(tx, handle, None, now))?;
                }
                let copy = profile.name_copy(pending.caller.user);
                let command = Command::Directory { principal, pending, of_an_account };
                let answer = self.commit_change(key, command, None).await?;
                // The workspace is authoritative. Even a no-op retry repairs a missed copy.
                if let Some((uid, name)) = copy {
                    let _ = self.db.write(|tx, _| store::set_name(tx, &uid, &name), |_| {});
                }
                return Ok(answer);
            }
            Change::Rename(name) => Some(Copy::Name(name.clone())),
            Change::Member(member) => {
                if let Some(user) = member.returning_user() {
                    self.departure(key, user, "inactive")?;
                }
                member.account.map(|uid| Copy::Membership(uid, member.returning))
            }
            Change::CreateBot(bot) => {
                // Server holds its turn until the workspace write, so no account can take this handle.
                of_an_account = !self.db.read(|tx| store::handle_is_free(tx, &bot.handle, None, now))?;
                None
            }
        };
        // Pre-mark even for a no-op: a previous write may have lost its reply.
        let mut dirty = false;
        if copy.is_some() {
            self.arm().await?;
            dirty = self.db.write(
                |tx, _| {
                    Self::still_here(tx, key, asks, principal, Clock.now())?;
                    let dirty = lifecycle::current(tx, key)?.dirty;
                    lifecycle::mark(tx, key, true)?;
                    Ok(dirty)
                },
                |_| {},
            )?;
        }
        // A bot cannot speak for presence. Its token sockets revalidate on every page.
        let leaving = departure.filter(|_| copy.is_some()).map(Departure::Member);
        let command = Command::Directory { principal, pending, of_an_account };
        let answer = self.commit_change(key, command, leaving).await?;
        if let Some(copy) = copy {
            // Success is final. A partial copy cannot settle another pending change.
            let _ = self.db.write(
                |tx, _| {
                    if !lifecycle::current(tx, key)?.active() {
                        return Err(identity::no_workspace().into());
                    }
                    match copy {
                        Copy::Name(name) => store::call_workspace(tx, key.id, &name)?,
                        Copy::Membership(uid, active) => store::set_membership(tx, &uid, key.id, active)?,
                    }
                    if !dirty {
                        lifecycle::mark(tx, key, false)?;
                    }
                    Ok(())
                },
                |_| {},
            );
        }
        Ok(answer)
    }

    fn departure(&self, key: &Key, target: impl Serialize, phase: &str) -> Result<()> {
        let source = serde_json::to_string(&(key, target)).map_err(|_| unavailable())?;
        self.withdraw
            .as_ref()
            .ok_or_else(unavailable)?
            .call2(&JsValue::UNDEFINED, &source.into(), &phase.into())
            .map_err(|_| unavailable())?;
        Ok(())
    }

    // An unanswered probe can cost the ephemeral word, but cannot end a working stream.
    async fn probe_departure(&self, key: &Key, target: Departure) -> &'static str {
        let probe = match target {
            Departure::Member(member) => Command::SameMember(member),
            Departure::Token(token) => Command::TokenWorks(token),
        };
        match self.call::<bool>(key, probe).await {
            Ok(true) => "keep",
            Ok(false) => "ended",
            Err(_) => "forget",
        }
    }

    #[cfg(feature = "worker-checks")]
    fn record_timing(&self, key: &Key, op: &row::Row, workspace_wait_ms: i64) {
        let Some(check) = &self.log else { return };
        if let (Some(run), Some([received, admitted])) = (&check.run, check.admission) {
            let timing = store::Timing { received, admitted, finished: Clock.now(), workspace_wait_ms };
            let _ = run.record_timing(&self.db, key, op, timing);
        }
    }

    async fn commit_change(&self, key: &Key, command: Command, leaving: Option<Departure>) -> Result<Value> {
        if let Some(target) = leaving {
            self.departure(key, target, "begin")?;
        }
        let reply = self.call::<CommitReply>(key, command).await;
        #[cfg(feature = "worker-checks")]
        if let Ok(done) = &reply {
            if let Some((op, first_wait)) = self.log.as_ref().and_then(|check| check.pending_timing)
                && let Some(wait) = done.waited_ms
            {
                self.record_timing(key, &op, wait.max(first_wait));
            }
            if done.not_noted {
                self.credential(CredentialEvent::TokenNotNoted);
            }
        }
        if let Some(target) = leaving {
            let phase = match &reply {
                Ok(done) if done.answer.is_ok() => "ended",
                Ok(_) => "keep",
                Err(_) => self.probe_departure(key, target).await,
            };
            self.departure(key, target, phase)?;
        }
        reply?.answer // A lost reply is never success, regardless of the probe.
    }

    /// Workspace checked the target, role and confirmation. Re-resolve the exact session and
    /// workspace before spending its shared allowance. Workspace already charged a bearer.
    async fn commit(
        &self,
        key: &Key,
        asks: &Asks,
        principal: Principal,
        op: row::Row,
        checked: Checked,
    ) -> Result<Value> {
        if op.on_top != Some(Limit::Destroys) || op.needs_a_person() || op.id == "channel.add_member" {
            return Err(unavailable());
        }
        let now = Clock.now();
        if matches!(principal, Principal::Bearer(_)) && !checked.bearer_commit(op.id) {
            return Err(unavailable());
        }
        self.db.read(|tx| Self::still_here(tx, key, asks, principal, now))?;
        if matches!(principal, Principal::Session { .. }) {
            self.db.charge_destroys(asks, now)?;
        }
        let leaving = checked.revoking.map(Departure::Token);
        let command = Command::Commit { principal, op: op.id.into(), checked };
        self.commit_change(key, command, leaving).await
    }

    async fn request(
        &mut self,
        request: Request,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Value> {
        match self.operation(request, false, publication, grant).await? {
            Admitted::Done(value) => Ok(value),
            #[cfg(feature = "worker-checks")]
            Admitted::Files(_) => Err(unavailable()),
        }
    }

    async fn operation(
        &mut self,
        request: Request,
        approved: bool,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Admitted> {
        let (site, workspace) = (request.site.clone(), request.workspace.clone());
        self.admit(request, approved, publication, grant)
            .await
            .map_err(|e| identity::way_in(e, Some(site), workspace.as_deref()))
    }

    async fn admit(
        &mut self,
        request: Request,
        approved: bool,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Admitted> {
        let op = row::find(&request.op).ok_or_else(|| row::no_operation(&request.op))?;
        let now = Clock.now();
        let initial = request.checked_workspace.is_none() && publication.is_none();
        let direct = initial && grant.is_none();
        let from = request.address();
        let bearer = request.bearer().is_some();
        let asks = match grant.as_ref().map(|one| one.login) {
            Some(Login::Session(hash)) => {
                let me =
                    self.db.read(|tx| store::session(tx, &hash, now))?.ok_or_else(moot_server::addresses::ended)?;
                Asks { account: Some(me), caller: None }
            }
            Some(Login::Bearer(_)) => Asks::default(),
            None => Self::identify(&self.db, &request, now).map_err(|error| {
                if direct
                    && error.code == ErrorCode::Forbidden
                    && let Err(limited) = self.db.charge_address(AddressLimit::WrongSite, from, now)
                {
                    return limited.into();
                }
                error
            })?,
        };
        if (op.scope == Scope::Workspace) != request.workspace.is_some() {
            return Err(row::elsewhere(&op));
        }
        if direct {
            #[cfg(feature = "worker-checks")]
            self.begin_producers(op.id, bearer, now);
            if op.who != Who::Anyone && asks.account.is_none() {
                if bearer && request.workspace.is_none() {
                    self.wrong_key(AddressLimit::WrongToken, from, now)?;
                } else if !bearer && request.session()?.is_some() {
                    self.wrong_key(AddressLimit::WrongSession, from, now)?;
                }
            } else if op.who == Who::Anyone && op.limit == Limit::Others && asks.account.is_none() {
                self.db.charge_address(AddressLimit::Anonymous, from, now)?;
            } else if request.stream.is_none() && request.bytes.is_none() {
                // One ordinary session across workspaces. Raw uploads charge the uploader instead.
                self.db.charge(&asks, op.limit, now)?;
            }
        }
        if let Some(address) = &request.workspace {
            let principal = if let Some(me) = &asks.account {
                Principal::Session { uid: me.uid, id: me.session()?.id, used_at: me.used_at }
            } else if let Some(Login::Bearer(hash)) = grant.as_ref().map(|g| g.login) {
                Principal::Bearer(hash)
            } else {
                Principal::Bearer(secrets::hash(request.bearer().ok_or_else(identity::sign_in_first)?))
            };
            let key = self.db.read(|tx| lifecycle::route(tx, &address.to_lowercase()))?.unwrap_or_else(Key::nowhere);
            // Never forward the original credentials or body to a replacement workspace.
            let (staged, dispatched) = publication.unzip();
            if grant.as_ref().is_some_and(|g| g.key != key)
                || staged.as_ref().is_some_and(|file| file.plan.key != key)
                || request.checked_workspace.as_ref().is_some_and(|checked| checked != &key)
            {
                return Err(Self::changed_workspace(&asks, grant.is_some()));
            }
            let touch = initial && request.bytes.is_none() && grant.is_none();
            let raw = direct && matches!(request.stream.as_deref(), Some(Stream::Start { .. }));
            let command = Command::Call {
                principal,
                site: request.site,
                op: request.op,
                content_type: request.content_type,
                body: request.body,
                oversized: request.oversized,
                max_upload: request.max_upload.ok_or_else(unavailable)?,
                bytes: request.bytes.map(|bytes| crate::workspace::ByteAccess { id: bytes.id.parse().ok() }),
                initial,
                granted: grant.as_ref().map(|g| g.membership),
                stream: request.stream,
                staged,
            };
            let reply = self.send::<crate::workspace::CallReply>(&key, command, dispatched).await;
            // Only a failed initial token lookup counts. Never charge for a lost reply or recheck.
            if direct && bearer && matches!(&reply, Err(e) if e.code == ErrorCode::Unauthorized) {
                self.wrong_key(AddressLimit::WrongToken, from, Clock.now())?;
            }
            let reply = reply?;
            #[cfg(feature = "worker-checks")]
            if initial && let Some((user, wait, not_noted)) = reply.member {
                // No workspace context on a failed lookup, failed handoff or missing membership.
                if let Some(check) = self.log.as_mut() {
                    if let Some(context) = check.context.as_mut() {
                        context.workspace = Some(key.id);
                        context.user = Some(user);
                    }
                    if let Some(call) = &mut check.call {
                        call.member = Some((key.id, user));
                    }
                    // A preview cannot be sampled: its terminal handoff may never answer.
                    if matches!(reply.answer, Ok(CallResult::Directory(_) | CallResult::Commit(_))) {
                        check.pending_timing = wait.map(|ms| (op, ms));
                    } else if let Some(ms) = wait {
                        self.record_timing(&key, &op, ms);
                    }
                }
                if bearer && not_noted {
                    self.credential(CredentialEvent::TokenNotNoted);
                }
            }
            let answer = match reply.answer {
                Ok(CallResult::Answer(value)) => Ok(value),
                Ok(CallResult::Directory(pending)) => self.directory_change(&key, &asks, principal, op, pending).await,
                Ok(CallResult::Commit(checked)) => self.commit(&key, &asks, principal, op, checked).await,
                Ok(CallResult::NoMembership) => {
                    // A direct upload has no uploader bucket without a workspace user. Never
                    // fall back on a gate refusal, a handler's own 404 or a transfer recheck.
                    if raw || (direct && matches!(op.limit, Limit::Messages | Limit::Searches)) {
                        self.db.charge(&asks, Limit::Others, Clock.now())?;
                    }
                    return Err(identity::no_workspace());
                }
                Err(error) => Err(error),
            };
            if touch {
                self.touch(&asks);
            }
            // Presence lives on Server. Only collect it after Workspace admits this reader.
            let mut answer = answer?;
            if op.id == "client.boot" {
                let room = serde_json::to_string(&key).map_err(|_| unavailable())?;
                let users = self
                    .active
                    .as_ref()
                    .ok_or_else(unavailable)?
                    .call1(&JsValue::UNDEFINED, &room.into())
                    .map_err(|_| unavailable())?
                    .as_string()
                    .ok_or_else(unavailable)?;
                *answer.get_mut("active_user_ids").ok_or_else(unavailable)? =
                    serde_json::from_str(&users).map_err(|_| unavailable())?;
            }
            return Ok(Admitted::Done(answer));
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
        // Never run an approval-only operation until its passkey step has succeeded.
        if op.needs_a_person() && !approved {
            return Err(ApiError::new(ErrorCode::NeedsPerson, "A person must approve this in the browser."));
        }
        if matches!(op.id, "workspace.create" | "workspace.restore" | "workspace.delete") {
            self.arm().await?;
        }
        let now = Clock.now();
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
}

impl Server {
    fn reply(self, result: Result<Value>) -> std::result::Result<JsValue, JsValue> {
        #[cfg(feature = "worker-checks")]
        let (extra, context) = self.log.map_or((None, None), |check| {
            let extra = check.run.and_then(|run| run.extra(&self.db, Clock.now()));
            (extra, check.context.and_then(|context| serde_json::to_string(&context).ok()))
        });
        #[cfg(not(feature = "worker-checks"))]
        let (extra, context) = (None, None);
        response_with_log(result, extra, context)
    }
}

impl Database {
    fn dispatch(
        &self,
        message: &str,
        mut server: Server,
        approved_delete: bool,
        staged: Option<String>,
        content: Option<js_sys::Uint8Array>,
    ) -> Promise {
        let addresses = self.1.clone();
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            match request {
                Ok(mut request) if server.db.kind() == Kind::Server => {
                    if let Some(raw) = request.raw.take() {
                        if request.op != "file.upload" || request.bytes.is_some() || staged.is_some() {
                            return response(Err(unavailable()));
                        }
                        return uploads::start(server, request, raw, addresses).await;
                    }
                    if request.op == "file.download" {
                        let preparing = staged.is_none();
                        return match server.download(request, addresses, staged, content).await {
                            Ok(plan) if preparing => {
                                Ok(js_sys::Array::of2(&"download".into(), &plan.to_string().into()).into())
                            }
                            other => response(other),
                        };
                    }
                    if request.bytes.is_some() {
                        return response(Err(unavailable()));
                    }
                    let approved = approved_delete && request.op == "workspace.delete";
                    if request.op == "file.upload" {
                        let Some(value) = staged else {
                            return uploads::prepare(&mut server, request, addresses).await;
                        };
                        let file = serde_json::from_str(&value).map_err(|_| JsValue::UNDEFINED)?;
                        return uploads::publish(&mut server, request, file, None, None).await;
                    }
                    if staged.is_some() {
                        return response(Err(unavailable()));
                    }
                    let result = match server.operation(request, approved, None, None).await {
                        Ok(Admitted::Done(value)) => Ok(value),
                        #[cfg(feature = "worker-checks")]
                        Ok(Admitted::Files(plan)) => return Ok(check::CheckFiles::new(server, *plan).into()),
                        Err(error) => Err(error),
                    };
                    server.reply(result)
                }
                _ => response(Err(unavailable())),
            }
        })
    }
}

fn response(result: Result<Value>) -> std::result::Result<JsValue, JsValue> {
    response_with_log(result, None, None)
}

/// Refuse a known operation at the entry point, without calling an object.
#[wasm_bindgen]
pub fn wrong_method(id: &str, workspace: bool) -> std::result::Result<JsValue, JsValue> {
    let Some(op) = row::find(id) else { return Ok(JsValue::NULL) };
    let error = if (op.scope == Scope::Workspace) == workspace { row::not_with_post(&op) } else { row::elsewhere(&op) };
    response(Err(error))
}

fn response_with_log(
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

/// A server route that does not ask a workspace who is signed in.
#[wasm_bindgen]
pub fn nothing_here() -> std::result::Result<JsValue, JsValue> {
    response(Err(identity::nothing_here()))
}

/// The private Server counts active transfers, not sessions, tokens or attempts over time.
#[wasm_bindgen]
pub fn upload_refusal(active: usize) -> std::result::Result<JsValue, JsValue> {
    if active < attachments::UPLOADS {
        return Ok(JsValue::UNDEFINED);
    }
    response(Err(attachments::too_many_at_once(attachments::UPLOADS)))
}

#[wasm_bindgen]
impl Database {
    pub fn request(
        &self,
        message: &str,
        binding: Function,
        active: Function,
        withdraw: Function,
        arm: Function,
    ) -> Promise {
        let mut server = Server::new(self.0.clone(), binding);
        server.active = Some(active);
        server.withdraw = Some(withdraw);
        server.arm = Some(arm);
        self.dispatch(message, server, false, None, None)
    }

    pub fn finish_file(
        &self,
        message: &str,
        binding: Function,
        plan: String,
        content: Option<js_sys::Uint8Array>,
    ) -> Promise {
        self.dispatch(message, Server::new(self.0.clone(), binding), false, Some(plan), content)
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
        callbacks: js_sys::Array,
    ) -> Promise {
        let mut server = Server::new(self.0.clone(), binding);
        let callback = |i| callbacks.get(i).dyn_into::<Function>().ok();
        let measure = callback(0);
        server.arm = callback(1);
        server.active = callback(2);
        server.withdraw = callback(3);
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
                pending_timing: None,
                admission,
                producers,
                call: None,
            });
        }
        self.dispatch(message, server, false, None, None)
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
    pub fn approved_delete(&self, message: &str, binding: Function, arm: Function) -> Promise {
        let mut server = Server::new(self.0.clone(), binding);
        server.arm = Some(arm);
        self.dispatch(message, server, true, None, None)
    }

    /// Recheck a departure interrupted before Server could clean up socket attachments.
    pub fn probe_departure(&self, source: &str, binding: Function) -> Promise {
        let server = Server::new(self.0.clone(), binding);
        let target = serde_json::from_str::<(Key, Departure)>(source);
        future_to_promise(async move {
            let (key, target) = target.map_err(|_| JsValue::UNDEFINED)?;
            Ok(server.probe_departure(&key, target).await.into())
        })
    }

    /// Commit the local batch and return its absolute deadline before any repair RPC.
    pub fn server_expiry(&self, cleanup: bool) -> std::result::Result<Option<f64>, JsValue> {
        let now = Clock.now();
        let result = if cleanup {
            self.0.write(
                |tx, _| {
                    let correction = lifecycle::cleanup(tx, now)?;
                    Ok(lifecycle::next_cleanup(tx, now)?.into_iter().chain(correction).min())
                },
                |_| {},
            )
        } else {
            self.0.read(|tx| lifecycle::next_cleanup(tx, now))
        };
        result.map(|next| next.map(|at| at.0 as f64)).map_err(|_| JsValue::UNDEFINED)
    }

    pub fn repair(&self, binding: Function, deadline: f64) -> Promise {
        let server = Server::new(self.0.clone(), binding);
        future_to_promise(async move {
            if server.db.kind() != Kind::Server {
                return Err(JsValue::UNDEFINED);
            }
            let plan = server.repair(Time(deadline as i64)).await.map_err(|_| JsValue::UNDEFINED)?;
            serde_json::to_string(&plan).map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
        })
    }

    /// Only after the last page. Recheck the entire key and the purging flag in the same
    /// write that authorizes Forget, before the next RPC can reach the Workspace.
    pub fn files_removed(&self, binding: Function, sealed: &str) -> Promise {
        let server = Server::new(self.0.clone(), binding);
        let key = serde_json::from_str::<Key>(sealed);
        future_to_promise(async move {
            let key = key.map_err(|_| JsValue::UNDEFINED)?;
            if server.db.kind() != Kind::Server {
                return Err(JsValue::UNDEFINED);
            }
            server.db.write(|tx, _| lifecycle::files_removed(tx, &key), |_| {}).map_err(|_| JsValue::UNDEFINED)?;
            server.forget(&key).await.map_err(|_| JsValue::UNDEFINED)?;
            Ok(JsValue::UNDEFINED)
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
