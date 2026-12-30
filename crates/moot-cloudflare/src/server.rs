//! The directory owns admission and the cross-object turn. Each await is outside a transaction.
mod allow;
mod login;
pub(super) mod provider;
mod workspace;

use allow::Revoked;
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{
    Account, AccountShown, ApiError, CreateWorkspace, DID_NOT_WORK, ErrorBody, ErrorCode, InviteLink, MyWorkspace,
    Nothing, RestoreWorkspace, RevokeAccountToken, Scope, ServerWorkspace, Time, UpdateAccount, Who,
};
use moot_server::identity::{self, Asks, SignedIn, With};
use moot_server::store::{
    self, Kind, Store, access_expiry,
    lifecycle::{self, Entry, Key, Projection},
};
use moot_server::{
    Clock, access, directory, input, membership::Person, passkeys, preview, row, secrets, store::access_keys, tokens,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    cell::OnceCell,
    net::{IpAddr, Ipv4Addr},
    rc::Rc,
};
use wasm_bindgen::prelude::*;

use crate::{
    Access, Database,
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
    user_agent: Option<String>,
    address: Option<String>,
    body: String,
}

impl Request {
    fn bearer(&self) -> Option<&str> {
        let value = self.authorization.as_deref()?;
        let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
        scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
    }

    fn address(&self) -> IpAddr {
        let address =
            self.address.as_deref().and_then(|s| s.parse::<IpAddr>().ok()).unwrap_or(Ipv4Addr::UNSPECIFIED.into());
        match address.to_canonical() {
            IpAddr::V6(v6) => IpAddr::V6((v6.to_bits() >> 64 << 64).into()),
            v4 => v4,
        }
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
        if cookie.is_some() {
            self.check_origin()?;
        }
        Ok(cookie)
    }
}

struct Server {
    db: Rc<Store>,
    binding: Function,
    access: Rc<Access>,
    // Per turn, not per object. A new session or explicit sign-out wins over a refresh.
    cookie: OnceCell<String>,
    tie: OnceCell<String>,
}

impl Server {
    fn new(db: &Database, binding: Function) -> Option<Self> {
        Some(Self { db: db.0.clone(), binding, access: db.1.clone()?, cookie: OnceCell::new(), tie: OnceCell::new() })
    }

    /// A rejected RPC may still have committed. Never translate it into a negative probe.
    async fn call<T: DeserializeOwned>(&self, key: &Key, command: Command) -> Result<T> {
        let lost = || match &command {
            Command::Create { creation, .. } => creation.unconfirmed(),
            _ => unavailable(),
        };
        let body = serde_json::to_string(&(key, &command)).map_err(|_| unavailable())?;
        let sent = self
            .binding
            .call2(&JsValue::UNDEFINED, &key.id.to_string().into(), &body.into())
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| lost())?;
        let reply = JsFuture::from(sent).await.map_err(|_| lost())?.as_string().ok_or_else(lost)?;
        serde_json::from_str::<Result<T>>(&reply).map_err(|_| lost())?
    }

    fn identify(&self, request: &Request, now: Time) -> Result<Asks> {
        let account = if let Some(token) = request.bearer() {
            if request.workspace.is_some() {
                return Ok(Asks::default());
            }
            let page = format!("{}{}", request.site, identity::ACCOUNT_TOKENS);
            self.db.read(|tx| store::account_of_token(tx, Some(page.into()), &secrets::hash(token), now))?
        } else if let Some(value) = request.session()? {
            self.db.read(|tx| store::session(tx, &secrets::hash(value), now))?
        } else {
            None
        };
        Ok(Asks { account, caller: None })
    }

    fn touch(&self, asks: &Asks, request: &Request) {
        let now = Clock.now();
        if let Some(me) = &asks.account {
            let before = Time(now.0 - identity::HOUR);
            if me.used_at.is_none_or(|at| at.0 <= before.0) {
                let used = self.db.write(
                    |tx, _| match &me.with {
                        With::Session(session) => store::use_session(tx, session.id, now, before),
                        With::Token(_) => store::use_account_token(tx, &me.hash, now, before).map(|_| false),
                    },
                    |_| {},
                );
                if matches!(used, Ok(true))
                    && let Ok(Some(value)) = request.session()
                    && secrets::is_secret(value)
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

    fn expire_access(&self, now: Time) -> store::Result<Option<Time>> {
        let mut ended = None;
        let result = self.db.write(
            |tx, _| {
                let batch = access_expiry::remove(tx, now)?;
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

    async fn repair(&self) -> Result<Option<Time>> {
        let now = Clock.now();
        let (floor, pending) = self.db.write(
            |tx, _| {
                let floor = lifecycle::heartbeat(tx, now)?;
                Ok((floor, lifecycle::repair_batch(tx, now, floor)?))
            },
            |_| {},
        )?;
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
        Ok(self.db.read(|tx| lifecycle::next_wake(tx, now, Some(floor)))?)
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
        for key in keys {
            shown.workspaces.extend(self.call::<Option<MyWorkspace>>(&key, Command::Mine(me.uid)).await?);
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

    async fn delete(&self, address: &str, target_id: Option<i64>, me: &SignedIn, actor: store::Actor) -> Result<Value> {
        let now = Clock.now();
        let (one, _) = self.write_credentials(
            |tx, out| {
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

    async fn request(&self, mut request: Request, first_use: Function) -> Result<Value> {
        // A Worker never runs the demo. Treat its step as unknown before browser admission.
        let op =
            row::find(&request.op).filter(|op| op.id != "auth.demo").ok_or_else(|| row::no_operation(&request.op))?;
        match self.admit(op, &mut request, first_use).await {
            // An unknown passkey is not a missing token.
            Err(e) if op.who != Who::Anyone => {
                Err(identity::way_in(e, Some(request.site), request.workspace.as_deref()))
            }
            answer => answer,
        }
    }

    async fn admit(&self, op: row::Row, request: &mut Request, first_use: Function) -> Result<Value> {
        if (op.scope == Scope::Workspace) != request.workspace.is_some() {
            return Err(row::elsewhere(&op));
        }
        let now = Clock.now();
        // Registration belongs to a workspace, but a browser without an account must be able to
        // start it. Only Server handles the credential and opens the session.
        let registration = matches!(op.id, "invite.start" | "invite.finish" | "invite.use_provider");
        if op.scope == Scope::Server && op.right.is_none() {
            request.check_origin()?;
            if request.bearer().is_some() {
                return Err(identity::browsers_only());
            }
        }
        if registration && (request.origin.is_some() || request.fetch_site.is_some()) {
            // Never consume an attempt presented from another origin. Without a cookie, a
            // non-browser may omit both headers. A bearer always takes precedence over cookies.
            request.check_origin()?;
        }
        let asks = self.identify(request, now)?;
        if let Some(address) = &request.workspace
            && !registration
        {
            let principal = if let Some(token) = request.bearer() {
                Principal::Bearer(secrets::hash(token))
            } else {
                let me = asks.account()?;
                Principal::Session { uid: me.uid, id: me.session()?.id, used_at: me.used_at }
            };
            let key = self.db.read(|tx| lifecycle::route(tx, &address.to_lowercase()))?.unwrap_or_else(Key::nowhere);
            if crate::workspace::Preview::handles(op.id) {
                return self.ask_workspace(&asks, op, request, key, principal).await;
            }
            let command = Command::Call {
                principal,
                site: request.site.clone(),
                op: request.op.clone(),
                content_type: request.content_type.clone(),
                body: std::mem::take(&mut request.body),
            };
            let answer = self.call::<Result<Value>>(&key, command).await?;
            self.touch(&asks, request);
            return answer;
        }
        let body = input::json(request.content_type.as_deref(), request.body.as_bytes());
        if op.needs_a_person()
            && let Some(answer) = self.requester(&asks, request).answered(&op, body.as_ref().ok())
        {
            return answer;
        }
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
        if op.limit == moot_api::Limit::Links {
            let refusal = self.db.write(
                |tx, _| {
                    self.access.keys.expire(tx, now)?;
                    access_keys::charge(tx, request.address(), now)
                },
                |_| {},
            )?;
            if let Some(error) = refusal {
                return Err(error);
            }
        }
        access::key_opens(&asks, &op, body.as_ref().ok())?;
        let fields = body.and_then(|v| input::fields(&op, v)).map(Value::Object);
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
                self.call::<()>(&key, check).await?;
            }
            self.registration(&asks, op, fields?, request, &key).await
        } else {
            self.handle(&asks, op, fields?, request).await
        };
        // Prearm before recording a first use, which can move expiry earlier. Touch is
        // best effort: a failure here must not lose the reply to a committed operation.
        if asks.account.as_ref().is_some_and(|me| me.token().is_some() && me.used_at.is_none()) {
            let Ok(armed) = first_use.call0(&JsValue::UNDEFINED).and_then(JsCast::dyn_into::<Promise>) else {
                return answer;
            };
            if JsFuture::from(armed).await.is_err() {
                return answer;
            }
        }
        self.touch(&asks, request);
        answer
    }

    async fn handle(&self, asks: &Asks, op: row::Row, input: Value, request: &Request) -> Result<Value> {
        let site = || passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable);
        match op.id {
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
        question: Option<&moot_server::questions::Question>,
    ) -> Result<Value> {
        let asked_by = question.and_then(|one| one.asked_by());
        let target_id = question.and_then(|one| one.target_id);
        let site = &request.site;
        let now = Clock.now();
        let actor = || asks.actor(op.id, op.noting().ok_or_else(unavailable)?, asked_by);
        match op.id {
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
                self.delete(&which.address, target_id, asks.account()?, actor()?).await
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
                json(self.write_credentials(
                    |tx, _| tokens::revoke_account_token(tx, me, input, now),
                    |_| Some(Revoked::AccountToken { account: me.id, id }),
                )?)
            }
            "account.show" => {
                let floor = self.db.write(|tx, _| lifecycle::heartbeat(tx, now), |_| {})?;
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

#[wasm_bindgen]
impl Database {
    pub fn request(&self, message: &str, binding: Function, first_use: Function) -> Promise {
        let server = Server::new(self, binding);
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            match (server, request) {
                (Some(server), Ok(request)) if server.db.kind() == Kind::Server => response(
                    server.request(request, first_use).await,
                    server.cookie.into_inner(),
                    server.tie.into_inner(),
                ),
                _ => response(Err(unavailable()), None, None),
            }
        })
    }
}

fn response(
    result: Result<Value>,
    cookie: Option<String>,
    tie: Option<String>,
) -> std::result::Result<JsValue, JsValue> {
    // Older ingress reads the fourth field as the public deployment receipt. Only Server fills it in.
    let deployment = None::<String>;
    let encoded = match result {
        Ok(value) => serde_json::to_string(&(200, value, cookie, deployment, tie)),
        Err(error) => {
            serde_json::to_string(&(error.code.status(), ErrorBody { error }, cookie, deployment, None::<String>))
        }
    };
    encoded.map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
}

#[wasm_bindgen]
impl Database {
    pub fn needs_repair_alarm(&self, op: &str) -> bool {
        matches!(
            op,
            "workspace.create"
                | "workspace.delete"
                | "workspace.restore"
                | "allow.answer"
                | "account.update"
                | "invite.join"
                | "invite.finish"
                | "setup.finish"
        )
    }

    pub fn needs_access_alarm(&self, op: &str) -> bool {
        matches!(op, "account.create_token" | "account.sign_in_link")
            || row::find(op).is_some_and(|op| op.limit == moot_api::Limit::Links)
    }

    /// Keep a pre-existing alarm in JS. Only a cold object or a directory mutation
    /// needs to rediscover directory work as well as the indexed access deadlines.
    pub fn next_wake(&self, directory: bool) -> std::result::Result<Option<f64>, JsValue> {
        let now = Clock.now();
        self.0
            .read(|tx| {
                let access = access_expiry::next(tx, now)?;
                let repair = if directory { lifecycle::next_wake(tx, now, None)? } else { None };
                Ok(access.into_iter().chain(repair).min().map(|t| t.0 as f64))
            })
            .map_err(|_| JsValue::UNDEFINED)
    }

    pub fn expire_access(&self, binding: Function) -> std::result::Result<Option<f64>, JsValue> {
        let server = Server::new(self, binding).ok_or(JsValue::UNDEFINED)?;
        server.expire_access(Clock.now()).map(|next| next.map(|t| t.0 as f64)).map_err(|_| JsValue::UNDEFINED)
    }

    pub fn repair(&self, binding: Function) -> Promise {
        let server = Server::new(self, binding);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            if server.db.kind() != Kind::Server {
                return Err(JsValue::UNDEFINED);
            }
            let next = server.repair().await.map_err(|_| JsValue::UNDEFINED)?;
            Ok(next.map_or(JsValue::NULL, |t| JsValue::from_f64(t.0 as f64)))
        })
    }
}
