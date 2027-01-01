//! The directory owns admission and the cross-object turn. Each await is outside a transaction.
pub(crate) mod incoming;
mod mcp;
mod refresh;

mod allow;
mod downloads;
mod login;
pub(super) mod provider;
pub(crate) mod stream;
mod uploads;
mod workspace;

use allow::Revoked;
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{
    Account, AccountShown, ApiError, CreateWorkspace, DID_NOT_WORK, ErrorBody, ErrorCode, InviteLink, Limit,
    MyWorkspace, Nothing, RestoreWorkspace, RevokeAccountToken, Scope, ServerWorkspace, Time, UpdateAccount, Who,
};
use moot_server::identity::{self, Asks, SignedIn, With};
use moot_server::log::{AddressEvent, CredentialCall, CredentialEvent};
use moot_server::store::{
    self, AddressLimit, Kind, Store, access_expiry,
    lifecycle::{self, Entry, Key, Membership, Projection},
};
use moot_server::{
    ActionPage, Clock, access, approval, attachments, directory, input,
    membership::Person,
    passkeys, preview,
    questions::{self, Question},
    row, secrets,
    store::access_keys,
    tokens,
    workspace_tokens::Target,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    cell::{Cell, OnceCell},
    net::{IpAddr, Ipv4Addr},
    rc::Rc,
};
use wasm_bindgen::prelude::*;

use crate::{
    Access, Database,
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
    mcp_number: Option<moot_api::Number>,
    address: Option<String>,
    max_upload: Option<u64>,
    user_agent: Option<String>,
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

// Only the edge supplies this field. Absent or malformed peers share one bucket, as on HTTP.
fn peer(value: Option<&str>) -> IpAddr {
    identity::address_group(value.and_then(|s| s.parse().ok()).unwrap_or(Ipv4Addr::UNSPECIFIED.into()))
}

/// Use the rate-limit address group and, for IPv6, the enclosing network too.
#[wasm_bindgen]
pub fn body_peer(value: Option<String>) -> Vec<String> {
    let address = peer(value.as_deref());
    let mut groups = vec![address.to_string()];
    if let IpAddr::V6(v6) = address {
        groups.push(format!("{}/48", v6.to_bits() >> 80));
    }
    groups
}

fn bearer(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// The entry sends an empty string for a complete empty body, no string for an interrupted one.
pub(super) fn operation_input(content_type: Option<&str>, body: Option<&str>, oversized: bool) -> Result<Value> {
    if oversized {
        return Err(input::too_large());
    }
    input::json(content_type, body.ok_or_else(input::broke_off)?.as_bytes())
}

impl Request {
    fn input(&self) -> Result<Value> {
        operation_input(self.content_type.as_deref(), self.body.as_deref(), self.oversized)
    }

    fn address(&self) -> IpAddr {
        peer(self.address.as_deref())
    }

    fn login(&self) -> Result<Option<Login>> {
        if let Some(token) = self.bearer() {
            return Ok(Some(Login::Bearer(secrets::hash(token))));
        }
        Ok(self.session()?.map(|value| Login::Session(secrets::hash(value))))
    }

    fn bearer(&self) -> Option<&str> {
        self.authorization.as_deref().and_then(bearer)
    }

    fn how(&self) -> moot_api::AskedHow {
        if self.mcp_number.is_some() {
            return moot_api::AskedHow::Mcp;
        }
        approval::how(self.bearer().is_some(), self.user_agent.as_deref())
    }

    fn check_origin(&self) -> Result<()> {
        if self.origin.is_none() && self.fetch_site.is_none()
            || self.origin.as_ref().is_some_and(|origin| origin != &self.site)
            || self.fetch_site.as_deref().is_some_and(|site| site != "same-origin")
        {
            return Err(ApiError::new(ErrorCode::Forbidden, "This request came from another site."));
        }
        Ok(())
    }

    fn cookie(&self, prefix: &str) -> Option<&str> {
        self.cookie
            .as_deref()
            .into_iter()
            .flat_map(|header| header.split(';'))
            .find_map(|pair| pair.trim().strip_prefix(prefix))
    }

    fn session(&self) -> Result<Option<&str>> {
        let cookie = self.cookie("__Host-moot_session=");
        if self.bytes.is_none() && cookie.is_some() {
            self.check_origin()?;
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckRequest {
    number: moot_api::Number,
    cli: bool,
    http: bool,
    producers: bool,
    admission: Option<[Time; 2]>,
}

struct CheckLog {
    producers: bool,
    call: Option<CredentialCall>,
    context: Option<moot_server::log::HttpContext>,
    number: moot_api::Number,
    base: moot_server::log::Policy,
    run: Option<store::LogRun>,
    cli: bool,
    inspect: Function,
    #[cfg(feature = "worker-checks")]
    report_views: Option<Function>,
    measure: Option<Function>,
    sources: Vec<moot_api::SettingSource>,
    pending_timing: Option<(row::Row, i64)>,
    approval_wait: Cell<Option<i64>>,
    upload_renewal: Cell<bool>,
    admission: Option<[Time; 2]>,
}

impl CheckLog {
    fn member(&mut self, key: &Key, user: i64) {
        if let Some(context) = &mut self.context {
            context.workspace = Some(key.id);
            context.user = Some(user);
        }
        if let Some(call) = &mut self.call {
            call.member = Some((key.id, user));
        }
    }
}

mod check;
mod producers;
mod provider_log;

enum Admitted {
    Done(Value),
    Files(Box<check::Plan>),
}

struct Server {
    db: Rc<Store>,
    binding: Function,
    before_send: Option<Function>,
    access: Rc<Access>,
    // Per turn, not per object. A new session or explicit sign-out wins over a refresh.
    cookie: OnceCell<String>,
    tie: OnceCell<String>,
    active: Option<Function>,
    withdraw: Option<Function>,
    arm: Option<Function>,
    log: Option<CheckLog>,
    file_result: Option<Rc<FileResult>>,
    transport: OnceCell<producers::Transport>,
    visit: provider_log::Visit,
    defer_upload_cookie: Option<Function>,
}

/// Only a confirmed Workspace seal can authorize a prefix drain. Keep the prearmed retry
/// when any repair failed or the batch still has R2 work outside the directory turn.
#[derive(Default, Serialize)]
struct Repairs {
    failed: bool,
    sealed: Vec<Key>,
    next: Option<Time>,
}

/// The flag belongs to this publication only, not to the earlier inspection RPC.
type Publication<'a> = (Box<Staged>, &'a mut bool);

impl Server {
    fn new(db: &Database, binding: Function) -> Option<Self> {
        Some(Self {
            db: db.0.clone(),
            binding,
            access: db.1.clone()?,
            cookie: OnceCell::new(),
            tie: OnceCell::new(),
            before_send: None,
            active: None,
            withdraw: None,
            arm: None,
            defer_upload_cookie: None,
            log: None,
            file_result: None,
            transport: Default::default(),
            visit: Default::default(),
        })
    }

    /// After admission, before the first durable repair marker. Recheck authority after this await.
    async fn arm(&self, access: bool) -> Result<()> {
        let arm = self.arm.as_ref().ok_or_else(unavailable)?;
        let wake = arm
            .call1(&JsValue::UNDEFINED, &access.into())
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| unavailable())?;
        JsFuture::from(wake).await.map_err(|_| unavailable())?;
        Ok(())
    }

    /// A rejected RPC may still have committed. Never translate it into a negative probe.
    async fn call<T: DeserializeOwned>(&self, key: &Key, command: Command) -> Result<T> {
        self.send(key, command, None).await
    }

    async fn send<T: DeserializeOwned>(&self, key: &Key, command: Command, dispatched: Option<&mut bool>) -> Result<T> {
        let lost = || match &command {
            Command::Create { creation, .. } => creation.unconfirmed(),
            _ => unavailable(),
        };
        // Invalidate the sample before crossing the boundary. An unanswered turn can
        // still commit; neither a preview nor a later readback is its receipt.
        let approval = command.approval_turn();
        let previous = self.log.as_ref().filter(|_| approval).and_then(|log| log.approval_wait.take());
        let body = serde_json::to_string(&(key, &command)).map_err(|_| unavailable())?;
        // Even a throw from the binding can hide a successful commit.
        if let Some(dispatched) = dispatched {
            *dispatched = true;
        }
        let sent = self
            .binding
            .call2(&JsValue::UNDEFINED, &key.id.to_string().into(), &body.into())
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| lost())?;
        let reply = JsFuture::from(sent).await.map_err(|_| lost())?.as_string().ok_or_else(lost)?;
        if approval {
            let receipt = serde_json::from_str::<crate::workspace::ApprovalReply<T>>(&reply).map_err(|_| lost())?;
            if let (Some(log), Some(ms), Some(wait)) = (&self.log, previous, receipt.waited_ms) {
                log.approval_wait.set(Some(ms.max(wait)));
            }
            return receipt.answer;
        }
        serde_json::from_str::<Result<T>>(&reply).map_err(|_| lost())?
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

    fn charge_address(&self, kind: AddressLimit, address: IpAddr, now: Time) -> Result<()> {
        let charged = self.db.charge_address(kind, address, now);
        match kind {
            AddressLimit::WrongToken => self.wrong_key(CredentialEvent::BadToken, address),
            AddressLimit::WrongSession => self.wrong_key(CredentialEvent::BadSession, address),
            AddressLimit::WrongWebhook => self.wrong_key(CredentialEvent::BadWebhook, address),
            AddressLimit::WrongSite | AddressLimit::Anonymous => {}
        }
        if matches!(&charged, Err(store::Error::Api(e)) if e.code == ErrorCode::RateLimited) {
            self.address_event(address, AddressEvent::Limited(Limit::Others));
        }
        charged.map_err(Into::into)
    }

    fn touch(&self, asks: &Asks, request: &Request) {
        self.note_use(asks, &request.op, request.session().ok().flatten());
    }

    fn note_use(&self, asks: &Asks, op: &str, cookie: Option<&str>) {
        let now = Clock.now();
        if let Some(me) = &asks.account {
            let before = Time(now.0 - identity::HOUR);
            if me.used_at.is_none_or(|at| at.0 <= before.0) {
                let cookie = cookie.filter(|value| secrets::is_secret(value));
                // A download can finish in this turn. An upload may still need R2 cleanup.
                // Keep only a candidate until we know the final answer succeeded.
                if op == "file.download" {
                    if let Some(value) = cookie {
                        let _ = self.cookie.set(value.into());
                    }
                    return;
                }
                if op == "file.upload" {
                    if let (Some(defer), Some(value)) = (&self.defer_upload_cookie, cookie) {
                        let deferred = defer.call1(&JsValue::UNDEFINED, &value.into());
                        if let Some(log) = &self.log {
                            log.upload_renewal.set(deferred.is_ok());
                        }
                    }
                    return;
                }
                let used = self.db.write(
                    |tx, _| match &me.with {
                        With::Session(session) => store::use_session(tx, session.id, now, before),
                        With::Token(_) => store::use_account_token(tx, &me.hash, now, before).map(|_| false),
                    },
                    |_| {},
                );
                if used.is_err() {
                    self.credential(match me.with {
                        With::Session(_) => CredentialEvent::SessionNotNoted,
                        With::Token(_) => CredentialEvent::ServerTokenNotNoted,
                    });
                }
                if matches!(used, Ok(true))
                    && let Some(value) = cookie
                {
                    let _ = self.cookie.set(value.into());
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
        self.publish(key).await
    }

    async fn publish(&self, key: &Key) -> Result<()> {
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

    async fn push_browsers(&self, mut needed: store::push_queue::Needed) -> Result<store::push_queue::Browsers> {
        let mut all = store::push_queue::Browsers::default();
        for key in self.db.read(lifecycle::push_keys)? {
            if needed.iter().all(|n| *n == 0) {
                break;
            }
            let sample: store::push_queue::Browsers =
                self.call(&key, Command::Push(crate::push::Push::Browsers(needed))).await?;
            for ((seen, browsers), limit) in all.iter_mut().zip(sample).zip(&mut needed) {
                for browser in browsers {
                    seen.insert(browser);
                    if seen.len() >= *limit {
                        *limit = 0;
                        break;
                    }
                }
            }
        }
        Ok(all)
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

    fn expire_access(&self, now: Time) -> store::Result<Option<Time>> {
        let mut ended = None;
        let result = self.db.write(
            |tx, out| {
                let batch = access_expiry::remove(tx, out, now)?;
                let next = access_expiry::next(tx, now)?;
                ended = Some(batch);
                Ok(next)
            },
            |_| {},
        );
        if let Some(batch) = ended {
            self.retire_after(&result, Revoked::Expired(&batch));
        }
        result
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
            repairs.next = self.db.read(|tx| lifecycle::next_wake(tx, now, Some(floor)))?;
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

    /// A page that only shows the grace does not depend on writing it down.
    fn grace(&self, now: Time) -> store::Result<Time> {
        match self.db.write(|tx, _| lifecycle::heartbeat(tx, now), |_| {}) {
            Err(error) if error.is_storage() => self.db.read(|tx| lifecycle::grace(tx, now)),
            answer => answer,
        }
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
            let issuer = self.access.provider.as_ref().map(|p| p.protocol.issuer());
            Ok((
                AccountShown {
                    account: store::account(tx, me.id)?,
                    connected: issuer.is_some() && store::connected_to(tx, me.id)? == issuer,
                    server_wrong: None,
                    sign_in_links: store::links_made(tx, me.id, Clock.now())?,
                    workspaces: store::deleted_workspaces_of(tx, me.id, floor)?,
                },
                keys,
            ))
        })?;
        let mut warning = if me.server_admin && shown.account.server_admin { self.account_warning() } else { None };
        for key in &keys {
            let command = Command::Mine { uid: me.uid, warning: warning.as_ref().and_then(check::Warning::needed) };
            let (mine, wrong): (Option<MyWorkspace>, Option<bool>) = self.call(key, command).await?;
            shown.workspaces.extend(mine);
            if let Some(warning) = &mut warning {
                warning.add(wrong);
            }
        }
        if let Some(warning) = warning {
            shown.server_wrong = self.finish_warning(me, &keys, warning).await;
        }
        shown.workspaces = directory::by_name(shown.workspaces, |one| (&one.name, one.id)).items;
        Ok(shown)
    }

    async fn update_account(&self, me: &SignedIn, input: UpdateAccount) -> Result<Account> {
        let handle = directory::requested_handle(input)?;
        // The switcher omits deactivated users and can lag a committed join. Ask every open workspace.
        let keys = self.db.read(|tx| {
            let mut keys = Vec::new();
            for place in store::workspaces(tx)? {
                if !place.is_deleted
                    && place.ready
                    && let Some(key) = lifecycle::route(tx, &place.address)?
                {
                    keys.push(key);
                }
            }
            Ok(keys)
        })?;
        let mut affected = Vec::new();
        let mut of_a_bot = false;
        for key in keys {
            let check = Command::HandleOfBot { uid: me.uid, handle: handle.clone() };
            if let Some(taken) = self.call::<Option<bool>>(&key, check).await? {
                of_a_bot |= taken;
                affected.push(key);
            }
        }
        self.arm(false).await?;
        let account = self.db.write(
            |tx, _| {
                let account = directory::update_account(tx, me, &handle, of_a_bot, Clock.now())?;
                for key in &affected {
                    lifecycle::mark(tx, key, true)?;
                }
                Ok(account)
            },
            |_| {},
        )?;
        // The account is final. A failed copy or lost reply leaves its marker for the alarm.
        for key in affected {
            let _ = self.publish(&key).await;
        }
        Ok(account)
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
        self.arm(false).await?;
        let person = self.db.write(
            |tx, _| {
                identity::still_there(tx, me, Clock.now())?;
                lifecycle::mark(tx, &key, true)?;
                Ok(Person::of(&store::account(tx, me.id)?, me.uid))
            },
            |_| {},
        )?;
        json(self.join(&key, hash, person).await?)
    }

    async fn join(&self, key: &Key, hash: [u8; 32], person: Person) -> Result<MyWorkspace> {
        let (joined, projection): (MyWorkspace, Projection) =
            self.call(key, Command::Join { hash, person, names: self.names()? }).await?;
        // A confirmed join is final even if copying the directory fails. A full projection also
        // repairs any earlier join whose reply was lost. On storage failure dirty stays set.
        let copy = self.db.write(
            |tx, out| {
                if !lifecycle::current(tx, key)?.active() {
                    return Err(identity::no_workspace().into());
                }
                lifecycle::project(tx, out, key, &projection)
            },
            |_| {},
        );
        if let Err(store::Error::Api(error)) = copy {
            return Err(error);
        }
        Ok(joined)
    }

    async fn delete(
        &self,
        address: &str,
        question: Option<&Question>,
        me: &SignedIn,
        actor: store::Actor,
    ) -> Result<Value> {
        let now = Clock.now();
        let (one, _) = self.write_credentials(
            |tx, out| {
                // The alarm prearm can outlast the grant even under the Server gate.
                if let Some(one) = question
                    && !approval::may_still_ask(tx, one.by, now)?
                {
                    return Err(questions::page_over().into());
                }
                let target_id = question.and_then(|one| one.target_id);
                let floor = lifecycle::heartbeat(tx, now)?;
                let (one, changed) = directory::delete(tx, out, me, actor, (address, target_id), now, floor)?;
                let closed = changed.then(|| lifecycle::transition(tx, one.id)).transpose()?;
                Ok((one, closed))
            },
            |(_, closed)| closed.clone().map(Revoked::Closed),
        )?;
        json(self.sync_deleted(one).await)
    }

    /// The deletion and its audit are final. A failed handoff leaves the dirty marker for a retry
    /// or the alarm, not a refusal for Allow to cache. Closing may also recover an earlier join.
    async fn sync_deleted(&self, committed: ServerWorkspace) -> ServerWorkspace {
        if let Some(deadline) = committed.gone_at
            && let Ok(entry) = self.db.read(|tx| lifecycle::by_id(tx, committed.id))
            && entry.deleted.is_some()
            && entry.dirty
            && self.sync(&entry).await.is_ok()
            && let Ok(updated) = self.db.read(|tx| directory::there(tx, &committed.address, deadline))
        {
            return updated;
        }
        committed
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
            self.arm(false).await?;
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

    fn record_timing(&self, key: &Key, op: &row::Row, workspace_wait_ms: i64) {
        let Some(check) = &self.log else { return };
        if let (Some(run), Some([received, admitted])) = (&check.run, check.admission) {
            let now = Clock.now();
            let timing = store::Timing { received, admitted, finished: now, workspace_wait_ms };
            let _ = run.record_timing(&self.db, key, op, timing, now);
        }
    }

    async fn commit_change(&self, key: &Key, command: Command, leaving: Option<Departure>) -> Result<Value> {
        if let Some(target) = leaving {
            self.departure(key, target, "begin")?;
        }
        let reply = self.call::<CommitReply>(key, command).await;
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
            if phase == "ended" {
                self.retire_departure(key, target);
            }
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
        match self.operation(request, publication, grant).await? {
            Admitted::Done(value) => Ok(value),
            Admitted::Files(_) => Err(unavailable()),
        }
    }

    async fn operation(
        &mut self,
        mut request: Request,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Admitted> {
        // A Worker never runs the demo. Treat its step as unknown before browser admission.
        let op =
            row::find(&request.op).filter(|op| op.id != "auth.demo").ok_or_else(|| row::no_operation(&request.op))?;
        match self.admit(op, &mut request, publication, grant).await {
            // An unknown passkey is not a missing token.
            Err(e) if op.who != Who::Anyone => {
                Err(identity::way_in(e, Some(request.site), request.workspace.as_deref()))
            }
            answer => answer,
        }
    }

    async fn admit(
        &mut self,
        op: row::Row,
        request: &mut Request,
        publication: Option<Publication<'_>>,
        grant: Option<Grant>,
    ) -> Result<Admitted> {
        let now = Clock.now();
        let initial = request.checked_workspace.is_none() && publication.is_none();
        let direct = initial && grant.is_none();
        let from = request.address();
        let bearer = request.bearer().is_some();
        // Registration belongs to a workspace, but a browser without an account must be able to
        // start it. Only Server handles the credential and opens the session.
        let registration = matches!(op.id, "invite.start" | "invite.finish" | "invite.use_provider");
        let step = op.scope == Scope::Server && op.right.is_none();
        if (step || (registration && (request.origin.is_some() || request.fetch_site.is_some())))
            && let Err(error) = request.check_origin()
        {
            self.charge_address(AddressLimit::WrongSite, from, now)?;
            return Err(error);
        }
        let asks = match grant.as_ref().map(|one| one.login) {
            Some(Login::Session(hash)) => {
                let me =
                    self.db.read(|tx| store::session(tx, &hash, now))?.ok_or_else(moot_server::addresses::ended)?;
                Asks { account: Some(me), caller: None }
            }
            Some(Login::Bearer(_)) => Asks::default(),
            None => Self::identify(&self.db, request, now).map_err(|error| {
                if direct
                    && error.code == ErrorCode::Forbidden
                    && let Err(limited) = self.charge_address(AddressLimit::WrongSite, from, now)
                {
                    return limited;
                }
                error
            })?,
        };
        if (op.scope == Scope::Workspace) != request.workspace.is_some() {
            return Err(row::elsewhere(&op));
        }
        if direct {
            if let Some(number) = request.mcp_number
                && !self.log.as_ref().is_some_and(|log| log.producers)
            {
                // A transport-only sink still observes a resolved tool without numbered diagnostics.
                self.transport_keys(op.id, moot_api::AskedHow::Mcp, Some(number));
            }
            self.begin_producers(op.id, request, now);
            if op.who != Who::Anyone && asks.account.is_none() {
                if bearer && request.workspace.is_none() {
                    // A finished answer can survive its own grant. An exact match is not a bad key.
                    if op.needs_a_person()
                        && let Ok(body) = request.input()
                        && let Some(answer) = self.requester(&asks, request).answered(&op, Some(&body))
                    {
                        self.charge_address(AddressLimit::Anonymous, from, now)?;
                        return answer.map(Admitted::Done);
                    }
                    self.charge_address(AddressLimit::WrongToken, from, now)?;
                } else if !bearer && request.session()?.is_some() {
                    self.charge_address(AddressLimit::WrongSession, from, now)?;
                }
            } else if op.who == Who::Anyone && op.limit == Limit::Others && asks.account.is_none() {
                self.charge_address(AddressLimit::Anonymous, from, now)?;
            } else if request.stream.is_none() && request.bytes.is_none() {
                // One ordinary session across workspaces. Raw uploads charge the uploader instead.
                if let Err(error) = self.db.charge_call(&asks, &op, now) {
                    if request.mcp_number.is_some() && op.scope == Scope::Server {
                        self.touch_server(&asks, request).await;
                    }
                    return Err(error.into());
                }
            }
        }
        if let Some(address) = &request.workspace
            && !registration
        {
            let principal = if let Some(me) = &asks.account {
                Principal::Session { uid: me.uid, id: me.session()?.id, used_at: me.used_at }
            } else if let Some(Login::Bearer(hash)) = grant.as_ref().map(|g| g.login) {
                Principal::Bearer(hash)
            } else {
                Principal::Bearer(secrets::hash(request.bearer().ok_or_else(identity::sign_in_first)?))
            };
            let key = self.db.read(|tx| lifecycle::route(tx, &address.to_lowercase()))?.unwrap_or_else(Key::nowhere);
            if op.id == "push.keep" || crate::workspace::Preview::handles(op.id) {
                let answer = if op.id == "push.keep" {
                    self.refresh(request, &asks, &key, principal).await
                } else {
                    self.ask_workspace(&asks, op, request, key.clone(), principal).await
                };
                if let Some(wait) = self.log.as_ref().and_then(|log| log.approval_wait.get()) {
                    self.record_timing(&key, &op, wait);
                }
                return answer.map(Admitted::Done);
            }
            // Never forward the original credentials or body to a replacement workspace.
            let (staged, dispatched) = publication.unzip();
            if grant.as_ref().is_some_and(|g| g.key != key)
                || staged.as_ref().is_some_and(|file| file.plan.key != key)
                || request.checked_workspace.as_ref().is_some_and(|checked| checked != &key)
            {
                return Err(Self::changed_workspace(&asks, grant.is_some()));
            }
            let touch = match op.id {
                "file.download" => !initial && request.bytes.is_none(),
                _ => initial && grant.is_none(),
            };
            let raw = direct && matches!(request.stream.as_deref(), Some(Stream::Start { .. }));
            let command = Command::Call {
                principal,
                site: request.site.clone(),
                op: request.op.clone(),
                content_type: request.content_type.clone(),
                body: request.body.take(),
                notify: self.before_send.is_some(),
                oversized: request.oversized,
                max_upload: request.max_upload.ok_or_else(unavailable)?,
                bytes: request.bytes.take().map(|bytes| crate::workspace::ByteAccess { id: bytes.id.parse().ok() }),
                initial,
                granted: grant.as_ref().map(|g| g.membership),
                stream: request.stream.take(),
                staged,
            };
            let reply = self.send::<crate::workspace::CallReply>(&key, command, dispatched).await;
            // Only a failed initial token lookup counts. Never charge for a lost reply or recheck.
            if direct && bearer && matches!(&reply, Err(e) if e.code == ErrorCode::Unauthorized) {
                self.charge_address(AddressLimit::WrongToken, from, Clock.now())?;
            }
            let reply = reply?;
            if initial && let Some((user, wait, not_noted)) = reply.member {
                // No workspace context on a failed lookup, failed handoff or missing membership.
                if let Some(check) = self.log.as_mut() {
                    check.member(&key, user);
                    // A preview cannot be sampled: its terminal handoff may never answer.
                    if matches!(
                        reply.answer,
                        Ok(CallResult::Directory(_) | CallResult::Commit(_) | CallResult::Notify(_))
                    ) || (matches!(op.id, "file.upload" | "file.download") && reply.answer.is_ok())
                    {
                        check.pending_timing = wait.map(|ms| (op, ms));
                    } else if let Some(ms) = wait {
                        self.record_timing(&key, &op, ms);
                    }
                }
                if bearer && not_noted {
                    self.credential(CredentialEvent::TokenNotNoted);
                }
            }
            if !initial
                && let Some(result) = &self.file_result
                && let Some((_, Some(wait), _)) = reply.member
            {
                // A recheck that never reached the handler (or lost its reply) cannot complete a timing.
                result.confirmed.set(Some((key.clone(), wait, Clock.now())));
            }
            let answer = match reply.answer {
                Ok(CallResult::Answer(value)) => Ok(value),
                Ok(CallResult::Notify(fields)) if op.id == "message.send" => {
                    let before = self.before_send.as_ref().ok_or_else(unavailable)?;
                    let looking = self.prepare_push(before, &key).await?;
                    self.db.read(|tx| Self::still_here(tx, &key, &asks, principal, Clock.now()))?;
                    self.commit_change(&key, Command::Send { principal, fields, looking }, None).await
                }
                Ok(CallResult::Notify(_)) => Err(unavailable()),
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
                self.touch(&asks, request);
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
        if let Some(check) = self.log.as_mut() {
            let account = asks.account.as_ref().map(|me| me.id);
            if let Some(context) = &mut check.context {
                context.account = account;
            }
            if let Some(call) = &mut check.call {
                call.account = account;
            }
        }
        let body = request.input();
        if op.needs_a_person()
            && let Some(answer) = self.requester(&asks, request).answered(&op, body.as_ref().ok())
        {
            return answer.map(Admitted::Done);
        }
        let fields = self.server_input(&asks, op, body, request, now);
        // Native MCP notes every resolved server tool, even an input or permission refusal.
        if request.mcp_number.is_some() && fields.is_err() {
            self.touch_server(&asks, request).await;
        }
        if op.id == "server.check" {
            fields?;
            let answer = self.check(asks.account()?, request).await;
            if !matches!(answer, Ok(Admitted::Files(_))) {
                self.touch(&asks, request);
            }
            return answer;
        }

        let answer = if registration {
            let address = request.workspace.as_deref().ok_or_else(unavailable)?.to_lowercase();
            let key = self.db.read(|tx| lifecycle::route(tx, &address))?.unwrap_or_else(Key::nowhere);
            if let Some(token) = request.bearer() {
                let check = Command::Registration {
                    hash: secrets::hash(token),
                    site: request.site.clone(),
                    op: request.op.clone(),
                    valid: fields.is_ok(),
                };
                if let Some((user, not_noted)) = self.call::<Option<(i64, bool)>>(&key, check).await? {
                    if let Some(log) = &mut self.log {
                        log.member(&key, user);
                    }
                    if not_noted {
                        self.credential(CredentialEvent::TokenNotNoted);
                    }
                }
            }
            self.registration(&asks, op, fields?, request, &key).await
        } else {
            self.handle(&asks, op, fields?, request).await
        };
        self.link_result(op.id, &answer, from);
        self.touch_server(&asks, request).await;
        answer.map(Admitted::Done)
    }

    fn server_input(
        &self,
        asks: &Asks,
        op: row::Row,
        body: Result<Value>,
        request: &Request,
        now: Time,
    ) -> Result<Value> {
        access::admit(asks, op.who).map_err(|mut e| {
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
        if op.limit == moot_api::Limit::Links {
            let refusal = self.db.write(
                |tx, _| {
                    self.access.keys.expire(tx, now)?;
                    access_keys::charge(tx, request.address(), now)
                },
                |_| {},
            )?;
            if let Some(error) = refusal {
                self.address_event(request.address(), AddressEvent::Limited(Limit::Links));
                return Err(error);
            }
        }
        access::key_opens(asks, &op, body.as_ref().ok())?;
        body.and_then(|v| input::fields(&op, v)).map(Value::Object)
    }

    async fn touch_server(&self, asks: &Asks, request: &Request) {
        // Prearm before recording a first use, which can move expiry earlier. Touch is
        // best effort: a failure here must not lose the reply to a committed operation.
        if asks.account.as_ref().is_some_and(|me| me.token().is_some() && me.used_at.is_none())
            && self.arm(true).await.is_err()
        {
            return;
        }
        self.touch(asks, request);
    }

    async fn handle(&mut self, asks: &Asks, op: row::Row, input: Value, request: &Request) -> Result<Value> {
        let site = || passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable);
        let now = Clock.now();
        match op.id {
            "server.set_log" => {
                let actor = || asks.actor(op.id, op.noting().ok_or_else(unavailable)?, None);
                let check = self.log.as_mut().ok_or_else(unavailable)?;
                let me = asks.account()?;
                let change = moot_server::LogChange::of(&input::read(input)?).map_err(|mut error| {
                    if error.field.as_deref() == Some("log") {
                        error.message =
                            "Write error, warn, info or debug, optionally for a part like http=debug.".into();
                    }
                    error
                })?;
                let how = check.call.as_ref().map_or_else(|| request.how(), |call| call.how);
                let run = check.run.as_mut().ok_or_else(unavailable)?;
                let effective = run.change(&self.db, me, actor()?, &change, check.base, now).map_err(check_error)?;
                let changed = moot_server::log::event::server::log_changed {
                    account: me.id,
                    minutes: change.minutes(),
                    action: None,
                };
                if let Some(line) = changed.line(now, run.effective(check.base, now).levels, check.number, how) {
                    let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
                }
                return json(effective);
            }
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
                    if let Ok(retained) = self.db.record_report(record, check.number, now) {
                        #[cfg(feature = "worker-checks")]
                        if let Some(views) = &check.report_views {
                            if let Ok(value) = serde_json::to_string(&retained) {
                                let _ = views.call1(&JsValue::UNDEFINED, &value.into());
                            }
                            return json(moot_api::Done {});
                        }
                        if let Some(line) = retained.line {
                            let _ = check.inspect.call1(&JsValue::UNDEFINED, &line.into());
                        }
                    }
                }
                return json(moot_api::Done {});
            }
            "server.list_problems" if self.log.as_ref().is_some_and(|check| check.run.is_some()) => {
                let page = moot_server::ProblemPage::of(input::read(input)?)?;
                let me = asks.account()?;
                return json(self.db.read(|tx| page.server(tx, me, now, || store::problems(tx)))?);
            }
            _ if op.needs_a_person() => return self.meant(asks, op, input, request).await,
            "allow.show" => return json(self.show(asks, &site()?, input::read(input)?).await?),
            "allow.answer" => return json(self.answer(asks, &site()?, input::read(input)?, request).await?),
            "passkey.start" | "provider.start" => self.fresh(asks.account()?, &[site()?], Clock.now())?,
            _ => {}
        }
        self.run(asks, op, input, request, None).await
    }

    /// Run an admitted operation. Allow executes as the proving session, noting which token asked.
    async fn run(
        &self,
        asks: &Asks,
        op: row::Row,
        input: Value,
        request: &Request,
        question: Option<&Question>,
    ) -> Result<Value> {
        let asked_by = question.and_then(|one| one.asked_by());
        let target_id = question.and_then(|one| one.target_id);
        let site = &request.site;
        if matches!(op.id, "workspace.create" | "workspace.restore" | "workspace.delete") {
            self.arm(false).await?;
        }
        let now = Clock.now();
        let actor = || asks.actor(op.id, op.noting().ok_or_else(unavailable)?, asked_by);
        match op.id {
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
                let floor = self.grace(now)?;
                let all = self.db.read(|tx| store::all_workspaces(tx, floor))?;
                json(directory::by_name(all, |one| (&one.name, one.id)))
            }
            "workspace.delete" => {
                let which: moot_api::DeleteWorkspace = input::read(input)?;
                self.delete(&which.address, question, asks.account()?, actor()?).await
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
            "account.list" => {
                let (me, input) = (asks.account()?, input::read(input)?);
                json(self.db.read(|tx| directory::list_accounts(tx, me, input, now))?)
            }
            "account.update" => json(self.update_account(asks.account()?, input::read(input)?).await?),
            "account.set_admin" => {
                let (me, input, actor) = (asks.account()?, input::read(input)?, actor()?);
                // Both direct and approved no-ops returned the preview's `already` before run.
                json(self.write_credentials(
                    |tx, out| directory::set_admin(tx, out, me, input, target_id, actor, now),
                    |changed| Some(Revoked::Management { account: changed.id, admin: changed.server_admin }),
                )?)
            }
            "account.create_token" => {
                let make = tokens::create_account_token(asks.account()?.clone(), input::read(input)?, now)?;
                json(self.db.write(make, |_| {})?)
            }
            "account.list_tokens" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                json(self.db.read(|tx| tokens::list_account_tokens(tx, me, now))?)
            }
            "account.revoke_token" => {
                let me = asks.account()?;
                let which: RevokeAccountToken = input::read(input)?;
                let sure = which.sure;
                let found = self.db.read(|tx| tokens::ask_revoke(tx, me, which, now))?;
                if !sure && let Some(lines) = found.lines {
                    return Err(preview::sure_first(preview::about(None, &op, lines, &found.input)));
                }
                let input: RevokeAccountToken = input::read(found.input)?;
                let id = input.token_id.ok_or_else(unavailable)?;
                self.db.charge_destroys(asks, now)?;
                json(self.write_credentials(
                    |tx, _| tokens::revoke_account_token(tx, me, input, now),
                    |_| Some(Revoked::AccountToken { account: me.id, id }),
                )?)
            }
            "account.show" => {
                let floor = self.grace(now)?;
                json(self.mine(asks.account()?, floor).await?)
            }
            "invite.join" | "invite.show" => {
                let InviteLink { url } = input::read(input)?;
                self.invite(&url, site, asks, op.id == "invite.join").await
            }
            _ => self.login(asks, op, input, request, asked_by).await,
        }
    }
}

/// Only the terminal Server can confirm an admitted Workspace reply or failed renewal.
#[derive(Default)]
struct FileResult {
    confirmed: Cell<Option<(Key, i64, Time)>>,
    not_noted: Cell<bool>,
}

/// One private receipt per invocation, never part of a plan or a second admission.
#[wasm_bindgen]
pub struct FileLog {
    run: store::LogRun,
    context: Option<moot_server::log::HttpContext>,
    timing: Option<([Time; 2], (row::Row, i64))>,
    credential: Option<(CredentialCall, moot_server::log::Policy, Function)>,
    result: Rc<FileResult>,
}

#[wasm_bindgen]
impl FileLog {
    pub fn confirm(
        &self,
        db: &Database,
        message: &str,
        binding: Function,
        plan: String,
        content: Option<js_sys::Uint8Array>,
    ) -> Promise {
        let server = Server::new(db, binding).map(|mut server| {
            server.file_result = Some(self.result.clone());
            server
        });
        db.dispatch(message, server, Some(plan), content)
    }

    pub fn finish(mut self, db: &Database, env: &JsValue, failed_refresh: bool) -> Option<String> {
        let now = Clock.now();
        let extra = self.run.finish(&db.0, deployment(env), now).ok()?;
        if let (Some(([received, admitted], (op, initial))), Some((key, wait, finished))) =
            (self.timing, self.result.confirmed.take())
        {
            let timing = store::Timing { received, admitted, finished, workspace_wait_ms: initial.max(wait) };
            let _ = self.run.record_timing(&db.0, &key, &op, timing, now);
        }
        if (failed_refresh || self.result.not_noted.get())
            && let Some((call, base, sink)) = self.credential
        {
            producers::credential(&db.0, &self.run, base, &sink, &call, CredentialEvent::SessionNotNoted);
        }
        let context = self.context.and_then(|value| serde_json::to_string(&value).ok());
        serde_json::to_string(&(extra, context)).ok()
    }
}

impl Server {
    fn file_plan(&mut self, kind: &str, plan: impl Into<JsValue>) -> JsValue {
        let parts = js_sys::Array::of2(&kind.into(), &plan.into());
        if let Some(CheckLog { run: Some(run), context, admission, pending_timing, call, base, inspect, .. }) =
            self.log.take()
        {
            let timing = admission.zip(pending_timing);
            let credential = call.map(|call| (call, base, inspect));
            parts.push(&FileLog { run, context, timing, credential, result: Rc::default() }.into());
        }
        parts.into()
    }

    fn reply(&mut self, result: Result<Value>) -> std::result::Result<JsValue, JsValue> {
        let (extra, context) = self.log.take().map_or((None, None), |check| {
            let extra = check.run.and_then(|run| run.extra(&self.db, Clock.now()));
            (extra, check.context.and_then(|context| serde_json::to_string(&context).ok()))
        });
        encode(result, self.cookie.get(), self.tie.get(), extra, context)
    }
}

impl Database {
    fn dispatch(
        &self,
        message: &str,
        server: Option<Server>,
        staged: Option<String>,
        content: Option<js_sys::Uint8Array>,
    ) -> Promise {
        let addresses = self.2.clone();
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            match (server, request) {
                (Some(mut server), Ok(mut request)) if server.db.kind() == Kind::Server => {
                    if staged.is_none() {
                        if request.raw.is_some() {
                            server.transport_keys("/{workspace}/api/v1/files", request.how(), None);
                        } else if request.bytes.is_some() {
                            server.transport_keys("/{workspace}/files/{id}/{name}", request.how(), None);
                        }
                    }
                    if let Some(raw) = request.raw.take() {
                        if request.op != "file.upload" || request.bytes.is_some() || staged.is_some() {
                            return response(Err(unavailable()));
                        }
                        return uploads::start(server, request, raw, addresses).await;
                    }
                    if request.op == "file.download" {
                        let preparing = staged.is_none();
                        return match server.download(request, addresses, staged, content).await {
                            Ok(plan) if preparing => Ok(server.file_plan("download", plan.to_string())),
                            Ok(answer) => {
                                // Encode once, before releasing the inline transfer reservation.
                                let cookie =
                                    server.cookie.get().filter(|value| match refresh_file(&server.db, value) {
                                        Ok(renewed) => renewed,
                                        Err(_) => {
                                            if let Some(result) = &server.file_result {
                                                result.not_noted.set(true);
                                            }
                                            false
                                        }
                                    });
                                encode(Ok(answer), cookie, None, None, None)
                            }
                            Err(error) if preparing => server.reply(Err(error)),
                            // A failed inline validation may already have a renewal candidate.
                            Err(error) => response(Err(error)),
                        };
                    }
                    if request.bytes.is_some() {
                        return response(Err(unavailable()));
                    }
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
                    let result = match server.operation(request, None, None).await {
                        Ok(Admitted::Done(value)) => Ok(value),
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

/// Only after a successful file operation, including any R2 cleanup. The browser
/// may have signed out or rotated this session while Server released its turn.
fn refresh_file(db: &Store, cookie: &str) -> store::Result<bool> {
    let now = Clock.now();
    db.write(
        |tx, _| {
            let Some(me) = store::session(tx, &secrets::hash(cookie), now)? else { return Ok(false) };
            let before = Time(now.0 - identity::HOUR);
            if me.used_at.is_some_and(|at| at > before) {
                return Ok(false); // Another call renewed it while this transfer was outside the gate.
            }
            store::use_session(tx, me.session()?.id, now, before)
        },
        |_| {},
    )
}

fn response(result: Result<Value>) -> std::result::Result<JsValue, JsValue> {
    encode(result, None, None, None, None)
}

/// Refuse a wrong method or unknown address at the entry point, without calling an object.
#[wasm_bindgen]
pub fn wrong_method(id: &str, workspace: bool) -> std::result::Result<JsValue, JsValue> {
    let Some(op) = row::find(id) else { return response(Err(row::no_operation(id))) };
    let error = if (op.scope == Scope::Workspace) == workspace { row::not_with_post(&op) } else { row::elsewhere(&op) };
    response(Err(error))
}

fn encode(
    result: Result<Value>,
    cookie: Option<&String>,
    tie: Option<&String>,
    extra: Option<(String, String, Time)>,
    context: Option<String>,
) -> std::result::Result<JsValue, JsValue> {
    // Keep successful bodies opaque in JS: event integers need not fit in a Number.
    let (status, body) = match result {
        Ok(value) => (200, serde_json::to_string(&value)),
        Err(error) => (error.code.status(), serde_json::to_string(&ErrorBody { error })),
    };
    body.and_then(|body| {
        serde_json::to_string(&(status, body, cookie, None::<String>, tie.filter(|_| status == 200), extra, context))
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

/// Whether a call can be answered from storage that takes no more writes.
#[wasm_bindgen]
pub fn looks(op: Option<String>) -> bool {
    op.and_then(|op| row::find(&op)).is_some_and(|op| op.only_looks())
}

fn needs_access_alarm(op: &str) -> bool {
    // Every session opening can trim older sessions. A proof can both renew a session
    // and execute a revocation. Provider callbacks and the expiry alarm prearm separately.
    matches!(
        op,
        "account.create_token"
            | "account.sign_in_link"
            | "account.update"
            | "auth.logout"
            | "auth.revoke_session"
            | "passkey.delete"
            | "provider.disconnect"
            | "allow.answer"
            | "setup.finish"
            | "invite.finish"
            | "auth.finish"
            | "auth.use_link"
            | "passkey.finish"
    ) || row::find(op).is_some_and(|op| op.limit == moot_api::Limit::Links)
}

#[wasm_bindgen]
impl Database {
    pub fn needs_access_alarm(&self, op: &str) -> bool {
        needs_access_alarm(op)
    }

    /// Discover an upgraded directory separately from idle credential cleanup.
    pub fn next_wake(&self, directory: bool) -> std::result::Result<Option<f64>, JsValue> {
        let now = Clock.now();
        self.0
            .read(|tx| if directory { lifecycle::next_wake(tx, now, None) } else { access_expiry::next(tx, now) })
            .map(|next| next.map(|t| t.0 as f64))
            .map_err(|_| JsValue::UNDEFINED)
    }

    pub fn expire_access(&self, binding: Function, now: i64) -> std::result::Result<Option<f64>, JsValue> {
        let server = Server::new(self, binding).ok_or(JsValue::UNDEFINED)?;
        server.expire_access(Time(now)).map(|next| next.map(|t| t.0 as f64)).map_err(|_| JsValue::UNDEFINED)
    }

    #[expect(clippy::too_many_arguments, reason = "Private Wasm binding with separately typed callbacks")]
    pub fn request(
        &self,
        message: &str,
        binding: Function,
        active: Function,
        before_send: Option<Function>,
        withdraw: Function,
        arm: Function,
        defer_upload_cookie: Function,
    ) -> Promise {
        let server = Server::new(self, binding).map(|mut server| {
            server.before_send = before_send;
            server.active = Some(active);
            server.withdraw = Some(withdraw);
            server.arm = Some(arm);
            server.defer_upload_cookie = Some(defer_upload_cookie);
            server
        });
        self.dispatch(message, server, None, None)
    }

    pub fn refresh_file(&self, cookie: &str) -> Option<bool> {
        refresh_file(&self.0, cookie).ok()
    }

    pub fn finish_file(
        &self,
        message: &str,
        binding: Function,
        plan: String,
        content: Option<js_sys::Uint8Array>,
    ) -> Promise {
        self.dispatch(message, Server::new(self, binding), Some(plan), content)
    }

    /// The entry supplies the number separately. Policy and deployment come from Server bindings.
    pub fn numbered_request(
        &self,
        message: &str,
        binding: Function,
        metadata: &str,
        env: &JsValue,
        inspect: Function,
        callbacks: js_sys::Array,
    ) -> Promise {
        let Some(mut server) = Server::new(self, binding) else { return Promise::reject(&JsValue::UNDEFINED) };
        let callback = |i| callbacks.get(i).dyn_into::<Function>().ok();
        let measure = callback(0);
        server.arm = callback(1);
        server.active = callback(2);
        server.withdraw = callback(3);
        server.defer_upload_cookie = callback(4);
        server.before_send = callback(5);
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
            if measure.is_some() && server.access.provider.is_some() {
                sources.extend(moot_server::settings::Login::sources());
            }
            server.log = Some(CheckLog {
                number,
                base,
                run,
                inspect,
                #[cfg(feature = "worker-checks")]
                report_views: callback(6),
                cli,
                context,
                measure,
                sources,
                pending_timing: None,
                approval_wait: Cell::default(),
                upload_renewal: Cell::default(),
                admission,
                producers,
                call: None,
            });
        }
        self.dispatch(message, Some(server), None, None)
    }

    /// A positive decision lets the entry emit its filtered individual line. None means no commit.
    pub fn record_http(&self, observation: &str, env: &JsValue) -> Option<bool> {
        let observation = serde_json::from_str(observation).ok()?;
        self.0.record_http(observation, deployment(env)?, Clock.now()).ok()
    }

    /// Publish only once the entire batch has committed. A failed sink never replays a batch.
    pub fn due_diagnostics(&self, env: &JsValue, inspect: Function) -> std::result::Result<Option<f64>, JsValue> {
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

    pub fn review_pushes(&self, binding: Function, env: &JsValue, sink: Function, saved: String, now: i64) -> Promise {
        let server = Server::new(self, binding);
        let review = crate::delivery::PushReview::new(self, env, sink, saved, now);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            let review = review.ok_or(JsValue::UNDEFINED)?;
            let needed = review.needed();
            let browsers = if needed.iter().any(|n| *n > 0) { server.push_browsers(needed).await.ok() } else { None };
            Ok(review.finish(&server.db, browsers).into())
        })
    }

    pub fn expire_pushes(&self, binding: Function, now: i64) -> Promise {
        let server = Server::new(self, binding);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            if server.db.kind() != Kind::Server {
                return Err(JsValue::UNDEFINED);
            }
            server.expire_pushes(Time(now)).await.map_err(|_| JsValue::UNDEFINED)?;
            Ok(JsValue::UNDEFINED)
        })
    }

    /// Recheck a departure interrupted before Server could clean up socket attachments.
    pub fn probe_departure(&self, source: &str, binding: Function) -> Promise {
        let server = Server::new(self, binding);
        let target = serde_json::from_str::<(Key, Departure)>(source);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            let (key, target) = target.map_err(|_| JsValue::UNDEFINED)?;
            let phase = server.probe_departure(&key, target).await;
            if phase == "ended" {
                server.retire_departure(&key, target);
            }
            Ok(phase.into())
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
        let server = Server::new(self, binding);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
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
        let server = Server::new(self, binding);
        let key = serde_json::from_str::<Key>(sealed);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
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

fn check_error(error: store::Error) -> ApiError {
    match error {
        store::Error::Api(error) => error,
        _ => unavailable(),
    }
}

/// Only the Server object has authority to identify a restart. No metadata travels in a request.
pub(super) fn deployment(env: &JsValue) -> Option<[u8; 32]> {
    let version = js_sys::Reflect::get(env, &"VERSION".into()).ok()?;
    let id = js_sys::Reflect::get(&version, &"id".into()).ok()?.as_string()?;
    (id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        }))
    .then(|| secrets::hash(&id))
}

const CATALOGUE: (&[&str], &[&str]) = include!(concat!(env!("OUT_DIR"), "/assets.rs"));
static ASSETS: &[&str] = CATALOGUE.0;

/// The asset binding may serve only this build's public names, with the same types as native.
#[wasm_bindgen]
pub fn web_asset(path: &str) -> Option<js_sys::Array> {
    let index = ASSETS.iter().position(|&name| name == path)?;
    let kind = *CATALOGUE.1.get(index)?;
    Some(js_sys::Array::of2(&kind.into(), &crate::page::POLICY.into()))
}

fn asset(path: &str) -> Option<&'static str> {
    ASSETS.iter().copied().find(|&file| file == path)
}

#[cfg(feature = "worker-checks")]
#[wasm_bindgen]
pub fn check_assets() -> js_sys::Array {
    ASSETS.iter().map(|&name| JsValue::from(name)).collect()
}
