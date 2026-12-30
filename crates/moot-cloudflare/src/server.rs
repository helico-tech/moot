//! The directory owns admission and the cross-object turn. Each await is outside a transaction.
#[cfg(feature = "worker-checks")]
pub(crate) mod incoming;
#[cfg(feature = "worker-checks")]
mod mcp;
#[cfg(feature = "worker-checks")]
mod refresh;

mod downloads;
pub(crate) mod stream;
mod uploads;
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{
    AccountShown, ApiError, CreateWorkspace, DID_NOT_WORK, ErrorBody, ErrorCode, InviteLink, Limit, MyWorkspace,
    RestoreWorkspace, Scope, Time,
};
use moot_server::identity::{self, Asks, SignedIn, With};
use moot_server::store::{
    self, Kind, Store,
    lifecycle::{self, Entry, Key, Membership, Projection},
};
use moot_server::{
    Clock, access, attachments, directory, input, membership::Person, row, secrets, workspace_tokens::Target,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

use crate::{
    Database,
    workspace::{CallResult, Change, Checked, Command, Names, Pending, Principal, Staged, Stream},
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

fn bearer(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

impl Request {
    fn login(&self) -> Result<Option<Login>> {
        if let Some(token) = self.bearer() {
            return Ok(Some(Login::Bearer(secrets::hash(token))));
        }
        Ok(self.session()?.map(|value| Login::Session(secrets::hash(value))))
    }

    fn bearer(&self) -> Option<&str> {
        self.authorization.as_deref().and_then(bearer)
    }

    #[cfg(feature = "worker-checks")]
    fn principal(&self, asks: &Asks) -> Result<Principal> {
        if let Some(token) = self.bearer() {
            Ok(Principal::Bearer(secrets::hash(token)))
        } else {
            let me = asks.account()?;
            Ok(Principal::Session { uid: me.uid, id: me.session()?.id, used_at: me.used_at })
        }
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

struct Server {
    db: Rc<Store>,
    binding: Function,
    before_send: Option<Function>,
    active: Option<Function>,
    withdraw: Option<Function>,
    arm: Option<Function>,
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
        Self { db, binding, before_send: None, active: None, withdraw: None, arm: None }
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

    fn account_of_token(db: &Store, site: &str, hash: &[u8; 32], now: Time) -> Result<Option<SignedIn>> {
        let page = format!("{site}{}", identity::ACCOUNT_TOKENS);
        Ok(db.read(|tx| store::account_of_token(tx, Some(page.into()), hash, now))?)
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
            Self::account_of_token(db, &request.site, &secrets::hash(token), now)?
        } else if let Some(value) = request.session()? {
            db.read(|tx| store::session(tx, &secrets::hash(value), now))?
        } else {
            None
        };
        Ok(Asks { account, caller: None })
    }

    fn touch(&self, asks: &Asks) {
        let now = Clock.now();
        if let Some(me) = &asks.account {
            let before = Time(now.0 - identity::HOUR);
            if me.used_at.is_none_or(|at| at.0 <= before.0) {
                let _ = self.db.write(
                    |tx, _| match &me.with {
                        With::Session(session) => store::use_session(tx, session.id, now, before).map(drop),
                        With::Token(_) => store::use_account_token(tx, &me.hash, now, before),
                    },
                    |_| {},
                );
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

    async fn prepare_push(&self, before: &Function, key: &Key) -> Result<Vec<i64>> {
        let promise = before
            .call1(&JsValue::UNDEFINED, &key.address.as_str().into())
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| unavailable())?;
        let reply = JsFuture::from(promise).await.map_err(|_| unavailable())?.as_string().ok_or_else(unavailable)?;
        let (marked, looking): (Key, Vec<i64>) = serde_json::from_str(&reply).map_err(|_| unavailable())?;
        if &marked != key {
            return Err(unavailable());
        }
        Ok(looking)
    }

    async fn expire_pushes(&self, now: Time) -> Result<()> {
        use moot_server::store::push_expiry;
        let visit = self.db.write(|tx, _| push_expiry::visit(tx, now), |_| {})?;
        if let Some((key, check)) = visit {
            let command = Command::Push(crate::push::Push::Expire(check.clone()));
            let page = self.call(&key, command).await?;
            self.db.write(|tx, _| push_expiry::finish(tx, &key, &check, page, now), |_| {})?;
        }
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

    async fn commit_change(&self, key: &Key, command: Command, leaving: Option<Departure>) -> Result<Value> {
        if let Some(target) = leaving {
            self.departure(key, target, "begin")?;
        }
        let reply = self.call::<Result<Value>>(key, command).await;
        if let Some(target) = leaving {
            let phase = match &reply {
                Ok(Ok(_)) => "ended",
                Ok(Err(_)) => "keep",
                Err(_) => self.probe_departure(key, target).await,
            };
            self.departure(key, target, phase)?;
        }
        reply? // A lost reply is never success, regardless of the probe.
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
        &self,
        request: Request,
        approved: bool,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Value> {
        let (site, workspace) = (request.site.clone(), request.workspace.clone());
        self.admit(request, approved, publication, grant)
            .await
            .map_err(|e| identity::way_in(e, Some(site), workspace.as_deref()))
    }

    async fn admit(
        &self,
        request: Request,
        approved: bool,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Value> {
        let op = row::find(&request.op).ok_or_else(|| row::no_operation(&request.op))?;
        if (op.scope == Scope::Workspace) != request.workspace.is_some() {
            return Err(row::elsewhere(&op));
        }
        let now = Clock.now();
        let asks = match grant.as_ref().map(|one| one.login) {
            Some(Login::Session(hash)) => {
                let me =
                    self.db.read(|tx| store::session(tx, &hash, now))?.ok_or_else(moot_server::addresses::ended)?;
                Asks { account: Some(me), caller: None }
            }
            Some(Login::Bearer(_)) => Asks::default(),
            None => Self::identify(&self.db, &request, now)?,
        };
        if let Some(address) = &request.workspace {
            let initial = request.checked_workspace.is_none() && publication.is_none();
            // A JSON call counts against the session even for a missing workspace.
            if initial && request.stream.is_none() && request.bytes.is_none() {
                self.db.charge(&asks, op.limit, now)?;
            }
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
            let direct = initial && grant.is_none() && matches!(request.stream.as_deref(), Some(Stream::Start { .. }));
            let command = Command::Call {
                principal,
                site: request.site,
                op: request.op,
                content_type: request.content_type,
                body: request.body,
                notify: self.before_send.is_some(),
                oversized: request.oversized,
                bytes: request.bytes.map(|bytes| crate::workspace::ByteAccess { id: bytes.id.parse().ok() }),
                initial,
                granted: grant.as_ref().map(|g| g.membership),
                stream: request.stream,
                staged,
            };
            let answer = match self.send::<Result<CallResult>>(&key, command, dispatched).await? {
                Ok(CallResult::Answer(value)) => Ok(value),
                Ok(CallResult::Notify(fields)) if op.id == "message.send" => {
                    let before = self.before_send.as_ref().ok_or_else(unavailable)?;
                    let looking = self.prepare_push(before, &key).await?;
                    self.db.read(|tx| Self::still_here(tx, &key, &asks, principal, Clock.now()))?;
                    self.call::<Result<Value>>(&key, Command::Send { principal, fields, looking }).await?
                }
                Ok(CallResult::Notify(_)) => Err(unavailable()),
                Ok(CallResult::Directory(pending)) => self.directory_change(&key, &asks, principal, op, pending).await,
                Ok(CallResult::Commit(checked)) => self.commit(&key, &asks, principal, op, checked).await,
                Ok(CallResult::NoMembership) => {
                    // A direct upload has no uploader bucket without a workspace user. Never
                    // fall back on a gate refusal, a handler's own 404 or a transfer recheck.
                    if direct || matches!(op.limit, Limit::Messages | Limit::Searches) {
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
            return Ok(answer);
        }
        self.db.charge(&asks, op.limit, now)?;
        let body = request
            .body
            .ok_or_else(input::broke_off)
            .and_then(|b| input::json(request.content_type.as_deref(), b.as_bytes()));
        let fields = Self::server_input(&asks, op, body, &request.site)?;
        let answer = self.handle(&asks, op, fields, &request.site, approved).await;
        self.touch(&asks);
        answer
    }

    fn server_input(asks: &Asks, op: row::Row, body: Result<Value>, site: &str) -> Result<Value> {
        access::admit(asks, op.who).map_err(|mut e| {
            if op.id == "invite.join" {
                e.open_url = body
                    .as_ref()
                    .ok()
                    .and_then(|v| v["url"].as_str())
                    .and_then(|url| directory::invite_link(Some(site), None, url).ok())
                    .map(|(url, ..)| String::from(url).into());
            }
            e
        })?;
        access::key_opens(asks, &op, body.as_ref().ok())?;
        Ok(Value::Object(input::fields(&op, body?)?))
    }

    async fn handle(&self, asks: &Asks, op: row::Row, input: Value, site: &str, approved: bool) -> Result<Value> {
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
            #[cfg(feature = "worker-checks")]
            "server.info" => {
                input::read::<moot_api::Nothing>(input)?;
                json(moot_api::ServerInfo {
                    version: moot_server::VERSION.into(),
                    needs_setup: !self.db.read(store::has_accounts)?,
                    open_url: None,
                    provider: None,
                    demo: None,
                })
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

impl Database {
    fn dispatch(
        &self,
        message: &str,
        server: Server,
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
                            return uploads::prepare(&server, request, addresses).await;
                        };
                        let file = serde_json::from_str(&value).map_err(|_| JsValue::UNDEFINED)?;
                        return uploads::publish(&server, request, file, None, None).await;
                    }
                    if staged.is_some() {
                        return response(Err(unavailable()));
                    }
                    response(server.request(request, approved, None, None).await)
                }
                _ => response(Err(unavailable())),
            }
        })
    }
}

fn response(result: Result<Value>) -> std::result::Result<JsValue, JsValue> {
    // Keep the body opaque at the JS boundary. A stored event may contain integers that
    // cannot make a round trip through a JavaScript Number.
    let (status, body) = match result {
        Ok(value) => (200, serde_json::to_string(&value)),
        Err(error) => (error.code.status(), serde_json::to_string(&ErrorBody { error })),
    };
    body.and_then(|body| serde_json::to_string(&(status, body))).map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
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
        before_send: Option<Function>,
        withdraw: Function,
        arm: Function,
    ) -> Promise {
        let mut server = Server::new(self.0.clone(), binding);
        server.active = Some(active);
        server.before_send = before_send;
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

    /// Local tests start at the approval boundary. No request parameter can supply approval.
    #[cfg(feature = "worker-checks")]
    pub fn approved_delete(&self, message: &str, binding: Function, arm: Function) -> Promise {
        let mut server = Server::new(self.0.clone(), binding);
        server.arm = Some(arm);
        self.dispatch(message, server, true, None, None)
    }

    pub fn expire_pushes(&self, binding: Function, now: i64) -> Promise {
        let server = Server::new(self.0.clone(), binding);
        future_to_promise(async move {
            if server.db.kind() != Kind::Server {
                return Err(JsValue::UNDEFINED);
            }
            server.expire_pushes(Time(now)).await.map_err(|_| JsValue::UNDEFINED)?;
            Ok(JsValue::UNDEFINED)
        })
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
