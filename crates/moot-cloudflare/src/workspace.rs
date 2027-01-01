//! Private messages from Server. A browser never gets to supply a principal, object id or command.
use js_sys::futures as wasm_bindgen_futures;
mod allow;
pub use allow::Delivery;
pub use allow::{
    Authority, Grant, Mutation, MutationOutcome, PreparedApproval, Preview, Reviewed, RoleReceipt, RoleTarget,
    target_changed,
};
mod calls;
mod confirm;
mod directory;
mod incoming;
pub use confirm::Checked;
pub use directory::{Change, Pending};
use js_sys::{Function, Promise, Uint8Array, futures::JsFuture};
use moot_api::{ApiError, Done, DownloadFile, File, Limit, ListEvents, May, OneChat, OneFile, Scope, Time, UploadFile};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Store, Uid,
    lifecycle::{self, Key, Membership},
    upload_cleanup, uploads,
};
use moot_server::{
    ActionPage, Clock, access, addresses, attachments, chat, download, history, input, invitations, row, upload,
    workspace_tokens::Target,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::Database;
use crate::server::{json, operation_input, stream, unavailable};
use crate::webhooks::{arrivals, incarnation};
use moot_server::{push_protocol, webhooks};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Principal {
    Session { uid: Uid, id: i64, used_at: Option<Time> },
    Bearer([u8; 32]),
}

impl Principal {
    /// Charge only the verified caller, after the alarm write and its handoff deadline check.
    async fn after_guard(
        &self,
        db: &Store,
        key: &Key,
        page: Option<&str>,
        caller: Caller,
        turn: &Turn,
    ) -> Result<(Caller, Time), ApiError> {
        turn.arm().await?;
        let now = Clock.now();
        let current = db.read(|tx| self.identify(tx, key, page, now))?.ok_or_else(identity::sign_in_first)?;
        if current.key != caller.key
            || current.id != caller.id
            || current.person != caller.person
            || current.is_bot != caller.is_bot
        {
            return Err(identity::sign_in_first());
        }
        // Management expiry leaves a working write token. Never gain rights if the
        // clock moves back. Keep the matching effective role as well as the grant.
        Ok((if current.may <= caller.may { current } else { caller }, now))
    }

    fn recheck(&self, tx: &store::Transaction, key: &Key, page: Option<&str>, now: Time) -> store::Result<Asks> {
        let caller = self.identify(tx, key, page, now)?.ok_or_else(|| match self {
            Self::Session { .. } => identity::no_workspace(),
            Self::Bearer(_) => identity::sign_in_first(),
        })?;
        Ok(Asks { account: None, caller: Some(caller) })
    }

    fn identify(
        &self,
        tx: &store::Transaction,
        key: &Key,
        page: Option<&str>,
        now: Time,
    ) -> store::Result<Option<Caller>> {
        lifecycle::gate(tx, key, false)?;
        match self {
            Self::Session { uid, id, used_at } => {
                lifecycle::session_active(*used_at, now)?;
                Ok(store::user_of_account(tx, uid)?.map(|(user, role)| {
                    Caller::new(user, key.id, role, identity::Key::Session(*id), May::Manage, *used_at)
                }))
            }
            Self::Bearer(hash) => store::token_caller(tx, key.id, page, hash, now),
        }
    }
}

/// The same account handles used by native repair. JSON object keys cannot be byte arrays.
#[derive(Serialize, Deserialize)]
pub struct Names {
    current: Vec<(Uid, String)>,
    kept: Vec<String>,
}

impl From<Handles> for Names {
    fn from(handles: Handles) -> Self {
        Self { current: handles.of.into_iter().collect(), kept: handles.kept.into_iter().collect() }
    }
}

impl From<Names> for Handles {
    fn from(names: Names) -> Self {
        Self { of: names.current.into_iter().collect(), kept: names.kept.into_iter().collect(), ..Self::default() }
    }
}

/// The workspace supplies the owner for slots and the identity checked after storage I/O.
#[derive(Serialize, Deserialize)]
pub struct Owner {
    pub key: Key,
    pub membership: Membership,
}

#[derive(Serialize, Deserialize)]
pub struct UploadPlan {
    pub account: Uid,
    pub key: Key,
    pub membership: Membership,
    pub digest: String,
    pub checked: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub enum Prepared {
    Address(Owner, upload::Coming),
    Inline(UploadPlan, String),
}

#[derive(Serialize, Deserialize)]
pub struct Staged {
    pub plan: UploadPlan,
    pub name: String,
    pub intent: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Stream {
    Start { length: Option<u64> },
    Check { membership: Membership },
    Inspect { membership: Membership, size: u64, digest: String },
    Publish { coming: upload::Coming, head: Vec<u8>, size: u64 },
}

#[derive(Serialize, Deserialize)]
pub struct ByteAccess {
    pub id: Option<i64>,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub key: Key,
    pub account: Uid,
    pub membership: Membership,
    pub file: File,
    pub digest: String,
    pub name: String,
    pub inline: bool,
}

#[derive(Serialize, Deserialize)]
pub enum Command {
    Push(crate::push::Push),
    Refresh {
        principal: Principal,
        site: String,
        fields: Result<Value, ApiError>,
        commit: Option<crate::push::Refresh>,
    },
    Incoming {
        run: Option<i64>,
        number: Option<moot_api::Number>,
        hash: [u8; 32],
        body: Result<String, ApiError>,
    },
    Post {
        run: Option<i64>,
        number: Option<moot_api::Number>,
        hash: [u8; 32],
        id: i64,
        body: String,
        notification: crate::server::incoming::Notification,
    },
    McpBearer {
        hash: [u8; 32],
        touch: bool,
    },
    Probe,
    Health,
    CheckDatabase {
        run: Option<i64>,
        closed: bool,
    },
    Initialize {
        owner: Person,
        name: String,
    },
    Advance {
        closed: bool,
    },
    Reconcile {
        closed: bool,
        names: Names,
    },
    Mine {
        uid: Uid,
        warning: Option<store::push_queue::Down>,
    },
    DeliveryWarning(store::push_queue::Down),
    HandleOfBot {
        uid: Uid,
        handle: String,
    },
    Registration {
        hash: [u8; 32],
        site: String,
        op: String,
        valid: bool,
    },
    MayJoin {
        hash: [u8; 32],
        handle: String,
    },
    CheckScope {
        hash: [u8; 32],
    },
    PrepareApproval {
        principal: Principal,
        op: String,
        site: String,
        valid: bool,
    },
    CheckApproval {
        authority: Authority,
        input: Option<Preview>,
    },
    // Keep the existing private wire names during a rolling update.
    Create {
        authority: Authority,
        session: i64,
        creation: Mutation,
    },
    CheckRoleLoss(RoleTarget),
    ConfirmToken {
        authority: Authority,
        id: i64,
        hash: [u8; 32],
    },
    UndoToken {
        id: i64,
        hash: [u8; 32],
    },
    Listen(Vec<(stream::Reader, Option<i64>)>),
    Invite {
        hash: [u8; 32],
        uid: Option<Uid>,
    },
    Join {
        hash: [u8; 32],
        person: Person,
        names: Names,
    },
    Send {
        principal: Principal,
        fields: Value,
        looking: Vec<i64>,
    },
    Call {
        #[serde(default)]
        notify: bool,
        principal: Principal,
        site: String,
        op: String,
        content_type: Option<String>,
        body: Option<String>,
        oversized: bool,
        max_upload: u64,
        bytes: Option<ByteAccess>,
        granted: Option<Membership>,
        initial: bool,
        stream: Option<Box<Stream>>,
        staged: Option<Box<Staged>>,
    },
    Directory {
        principal: Principal,
        pending: Pending,
        of_an_account: bool,
    },
    Commit {
        principal: Principal,
        op: String,
        checked: Checked,
    },
    Stage {
        name: String,
        digest: String,
    },
    Discarded {
        name: String,
        intent: i64,
    },
    TokenWorks(Target),
    SameMember(lifecycle::Membership),
    VerifyPurge,
    Forget,
}

/// Private RPC result, separate from anything an operation can return.
#[derive(Serialize, Deserialize)]
pub enum CallResult {
    Answer(Value),
    Notify(Value),
    Commit(Checked),
    Directory(Pending),
    NoMembership,
}

#[derive(Serialize, Deserialize)]
pub struct CallReply {
    pub answer: Result<CallResult, ApiError>,
    pub member: Option<(i64, Option<i64>, bool)>,
}

impl Command {
    pub fn approval_turn(&self) -> bool {
        matches!(
            self,
            Self::Refresh { commit: Some(_), .. }
                | Self::CheckApproval { .. }
                | Self::Create { .. }
                | Self::ConfirmToken { .. }
                | Self::UndoToken { .. }
        )
    }
}

/// Keep the existing Ok/Err receipt and the wait for this Workspace turn together.
#[derive(Serialize, Deserialize)]
pub struct ApprovalReply<T> {
    #[serde(flatten)]
    pub answer: Result<T, ApiError>,
    pub waited_ms: Option<i64>,
}

/// Keep an explicit refusal distinct from a lost terminal reply. Only Server sees the diagnostics.
#[derive(Serialize, Deserialize)]
pub struct CommitReply {
    pub answer: Result<Value, ApiError>,
    pub not_noted: bool,
    pub waited_ms: Option<i64>,
}

impl CommitReply {
    fn new(answer: Result<Value, ApiError>, not_noted: bool, waited_ms: Option<f64>) -> Self {
        Self { answer, not_noted, waited_ms: waited_ms.map(|n| n as i64) }
    }
}

fn no_membership() -> Result<Value, ApiError> {
    json(CallReply { answer: Ok(CallResult::NoMembership), member: None })
}

/// A private instruction for Server, never part of the HTTP result or event log.
#[derive(Serialize)]
enum Signal {
    Pushes(store::push_queue::Notes),
    Typing { users: Vec<i64>, frame: String },
    Presence { key: Key, user: i64, session: Option<i64>, token: Option<i64>, active: bool },
}

#[wasm_bindgen]
impl Database {
    /// One contributor to the Workspace alarm. Return an absolute UTC deadline or no work.
    pub fn workspace_expiry(&self, now: i64, cleanup: bool) -> Result<Option<f64>, JsValue> {
        self.0
            .workspace_expiry(Time(now), cleanup)
            .map(|next| next.map(|at| at.0 as f64))
            .map_err(|_| JsValue::UNDEFINED)
    }

    /// The alarm has no request key. Have the host verify the object name before any deletion.
    pub fn membership_expiry(&self) -> Result<Option<String>, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(JsError::new("Not a workspace"));
        }
        self.0
            .read(|tx| {
                let Some(key) = lifecycle::active_key(tx)? else { return Ok(None) };
                let Some(at) = store::membership_expiry(tx)? else { return Ok(None) };
                Ok(Some(serde_json::to_string(&(key, at))?))
            })
            .map_err(|_| JsError::new("Could not schedule membership cleanup"))
    }

    pub fn expire_membership(&self, key: &str, now: i64) -> Result<Option<f64>, JsError> {
        if self.0.kind() != Kind::Workspace {
            return Err(JsError::new("Not a workspace"));
        }
        self.0
            .write(
                |tx, _| {
                    lifecycle::gate(tx, &serde_json::from_str(key)?, false)?;
                    store::expire_membership(tx, Time(now))
                },
                |_| {},
            )
            .map(|next| next.map(|at| at.0 as f64))
            .map_err(|_| JsError::new("Could not clean up memberships"))
    }

    /// Claim in a synchronous turn. The only R2 work is outside it, after the next alarm is durable.
    pub fn upload_plan(&self, now: i64, claim: bool) -> Result<String, JsError> {
        let plan = |tx: &store::Transaction| upload_cleanup::plan(tx, Time(now), claim);
        let result = if claim { self.0.write(|tx, _| plan(tx), |_| {}) } else { self.0.read(plan) };
        result
            .and_then(|plan| Ok(serde_json::to_string(&plan)?))
            .map_err(|_| JsError::new("Upload cleanup unavailable"))
    }

    pub fn uploads_removed(&self, key: &str, removals: &str, now: i64) -> Result<(), JsError> {
        self.0
            .write(
                |tx, _| {
                    let removed: Vec<_> = serde_json::from_str(removals)?;
                    upload_cleanup::finish(tx, &serde_json::from_str(key)?, &removed, Time(now))
                },
                |_| {},
            )
            .map_err(|_| JsError::new("Upload cleanup unavailable"))
    }

    /// Preflight only. The synchronous command below repeats the lookup after the alarm wait.
    pub fn event_guard(&self, message: &str) -> Result<bool, JsError> {
        let (key, command): (Key, Command) = serde_json::from_str(message)?;
        let now = Clock.now();
        let guard = match command {
            // This ordered call must establish identity before prearming, and may not
            // await between its handoff fence and the repeated synchronous lookup.
            Command::Call { principal, op, .. } if op == "push.unsubscribe" => {
                self.0.read(|tx| Ok(principal.identify(tx, &key, None, now)?.is_some()))
            }
            Command::Join { hash, person, names } => self.0.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                Ok(membership::joining(tx, &hash, &person.uid, now)?.is_some()
                    || !store::handle_changes(tx, &names.into(), None)?.is_empty())
            }),
            Command::Call { principal, op, notify, content_type, body, .. }
                if matches!(
                    op.as_str(),
                    "channel.create"
                        | "channel.join"
                        | "channel.update"
                        | "channel.unarchive"
                        | "channel.mark_read"
                        | "channel.set_notify"
                        // Checked::prepare can commit these directly without a Server handoff.
                        | "channel.archive"
                        | "channel.leave"
                        | "channel.add_member"
                        | "channel.remove_member"
                        | "message.edit"
                        | "dm.open"
                        | "message.react"
                        | "message.unreact"
                ) || (op == "message.send" && !notify) =>
            {
                self.0.read(|tx| {
                    let asks = principal.recheck(tx, &key, None, now)?;
                    let row = row::find(&op).ok_or(store::Error::Value)?;
                    access::admit(&asks, row.who)?;
                    access::key_opens(&asks, &row, None)?;
                    if row.on_top == Some(Limit::Destroys) {
                        let body = body.ok_or_else(input::broke_off)?;
                        let input = input::json(content_type.as_deref(), body.as_bytes())?;
                        let fields = Value::Object(input::fields(&row, input)?);
                        return Ok(!Checked::look(tx, &asks, &row, fields, now)?.handoff(row.id));
                    }
                    Ok(true)
                })
            }
            _ => return Ok(false),
        };
        match guard {
            Ok(value) => Ok(value),
            Err(store::Error::Api(_)) => Ok(false),
            Err(_) => Err(JsError::new("Could not check the workspace")),
        }
    }

    /// A typed reply or a redacted error. Never let a driver exception cross the binding.
    #[expect(clippy::too_many_arguments, reason = "Private Wasm binding with separately typed callbacks")]
    pub async fn receive(
        &self,
        message: String,
        counts: Function,
        arrivals: Function,
        webhook_now: i64,
        prearm: Function,
        measure: Option<Function>,
        waited_ms: Option<f64>,
        hook_log: Function,
    ) -> Result<js_sys::Array, JsError> {
        let mut turn = Turn {
            signal: None,
            counts,
            arrivals,
            hook_log,
            webhook_now: Time(webhook_now),
            prearm,
            measure,
            waited_ms,
        };
        let invalid = |_| JsError::new("Invalid workspace response");
        let reply = match serde_json::from_str::<(Key, Command)>(&message) {
            Ok((key, command)) if command.approval_turn() => {
                let answer = self.apply(key, command, &mut turn).await;
                serde_json::to_string(&ApprovalReply { answer, waited_ms: waited_ms.map(|n| n as i64) })
            }
            Ok((key, command)) => serde_json::to_string(&self.apply(key, command, &mut turn).await),
            Err(_) => serde_json::to_string(&Result::<(), _>::Err(unavailable())),
        }
        .map_err(invalid)?;
        let signal = turn.signal.as_ref().map(serde_json::to_string).transpose().map_err(invalid)?;
        Ok(js_sys::Array::of2(&reply.into(), &signal.into()))
    }
}

struct Turn {
    signal: Option<Signal>,
    counts: Function,
    arrivals: Function,
    hook_log: Function,
    webhook_now: Time,
    prearm: Function,
    measure: Option<Function>,
    waited_ms: Option<f64>,
}

impl Turn {
    fn pushes(&mut self, notes: store::push_queue::Notes) {
        if notes != store::push_queue::Notes::default() {
            self.signal = Some(Signal::Pushes(notes));
        }
    }

    async fn arm(&self) -> Result<(), ApiError> {
        let armed =
            self.prearm.call0(&JsValue::UNDEFINED).and_then(JsCast::dyn_into::<Promise>).map_err(|_| unavailable())?;
        JsFuture::from(armed).await.map_err(|_| unavailable())?;
        Ok(())
    }
}

impl Database {
    fn touch_token(&self, caller: &Caller, now: Time) -> bool {
        let before = Time(now.0 - identity::HOUR);
        caller.token().is_some_and(|id| {
            caller.used_at.is_none_or(|at| at.0 <= before.0)
                && self.0.write(|tx, _| store::use_token(tx, id, now, before), |_| {}).is_err()
        })
    }

    async fn apply(&self, key: Key, command: Command, turn: &mut Turn) -> Result<Value, ApiError> {
        let db = &self.0;
        if db.kind() != Kind::Workspace {
            return Err(unavailable());
        }
        let now = Clock.now();
        if key.id == 0 && !matches!(command, Command::Listen(_)) {
            // Do the same indexed lookup for a missing address, but never accept a result.
            return db
                .read(|tx| match command {
                    Command::Call { principal: Principal::Session { uid, .. }, .. } => {
                        store::user_of_account(tx, &uid)?;
                        Ok(no_membership()?)
                    }
                    Command::Incoming { hash, .. } => {
                        store::webhook_behind(tx, &hash)?;
                        Ok(json(crate::server::incoming::Admission::Missing)?)
                    }
                    Command::McpBearer { hash, .. } => {
                        store::token_caller(tx, 0, None, &hash, now)?;
                        Ok(Value::Bool(false))
                    }
                    Command::Refresh { principal: Principal::Session { uid, .. }, .. }
                    | Command::PrepareApproval { principal: Principal::Session { uid, .. }, .. } => {
                        store::user_of_account(tx, &uid)?;
                        Err(identity::no_workspace().into())
                    }
                    Command::Call { principal: Principal::Bearer(hash), .. }
                    | Command::Refresh { principal: Principal::Bearer(hash), .. }
                    | Command::PrepareApproval { principal: Principal::Bearer(hash), .. } => {
                        store::token_caller(tx, 0, None, &hash, now)?;
                        Err(identity::sign_in_first().into())
                    }
                    Command::Registration { hash, .. } => {
                        store::token_caller(tx, 0, None, &hash, now)?;
                        Ok(Value::Null) // not a local token; the invite check still cannot succeed
                    }
                    Command::Invite { hash, .. } | Command::MayJoin { hash, .. } => {
                        store::find_invite(tx, &hash, now)?;
                        Err(store::Error::WrongSchema)
                    }
                    _ => Err(store::Error::WrongSchema),
                })
                .map_err(Into::into);
        }
        let calls = calls::Calls { kv: &turn.counts, key: &key };
        let counts = &turn.arrivals;
        let webhook_now = turn.webhook_now;
        let incoming = |run, number| incoming::Incoming {
            db: self,
            key: &key,
            counts,
            now: webhook_now,
            run,
            number,
            log: &turn.hook_log,
        };
        match command {
            Command::Incoming { hash, body, run, number } => incoming(run, number).admit(hash, body, turn).await,
            Command::Post { hash, id, body, notification, run, number } => {
                let notes = incoming(run, number).post(hash, id, body, notification)?;
                turn.pushes(notes);
                Ok(Value::Null)
            }
            Command::Refresh { principal, site, fields, commit } => {
                let row = row::find("push.keep").ok_or_else(unavailable)?;
                let page = format!("{site}/{}/settings/tokens", key.address);
                let asks = db.read(|tx| principal.recheck(tx, &key, Some(&page), now))?;
                if commit.is_none() && asks.caller()?.token().is_some() {
                    let (current, now) =
                        principal.after_guard(db, &key, Some(&page), asks.caller()?.clone(), turn).await?;
                    let token = current.token().ok_or_else(unavailable)?;
                    let asks = Asks { account: None, caller: Some(current) };
                    db.charge(&asks, row.limit, now)?;
                    calls.record(db, asks.caller()?.id, token, now);
                }
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, &row, None)?;
                let fields = fields?;
                let Principal::Session { uid, id: session_id, .. } = principal else {
                    return Err(identity::browsers_only());
                };
                let user_id = asks.caller()?.id;
                let initial = commit.is_none();
                // As for Call, return handler errors separately from refusals before admission.
                let answer = (|| {
                    let moot_api::KeepPush { endpoint, p256dh, auth, secret } = input::read(fields)?;
                    if secret.is_some() {
                        return Err(unavailable());
                    }
                    let new = store::Subscription { user_id, session_id, endpoint, p256dh, auth };
                    let Some(commit) = commit else {
                        push_protocol::check(&new)?;
                        let off = db.read(|tx| store::push_expiry::Off::matching(tx, &new))?;
                        return json(off);
                    };
                    let too_many = crate::push::keep(db, &key, &uid, &new, commit)?;
                    turn.pushes(store::push_queue::Notes { too_many, ..Default::default() });
                    json(Done {})
                })();
                if initial { json((user_id, turn.waited_ms.map(|n| n as i64), answer)) } else { json(answer) }
            }
            Command::Push(push) => crate::push::workspace(db, &key, push),
            Command::McpBearer { hash, touch } => {
                let caller = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    store::token_caller(tx, key.id, None, &hash, now)
                })?;
                if !touch {
                    return Ok(Value::Bool(caller.is_some()));
                }
                // Discovery gets only a boolean. Only a failed write needs a member for its warning.
                json(caller.filter(|caller| self.touch_token(caller, now)).map(|caller| caller.id))
            }
            Command::Health => {
                db.write(
                    |tx, _| {
                        lifecycle::gate(tx, &key, false)?;
                        store::probe_write(tx)
                    },
                    |_| {},
                )?;
                json(key)
            }
            Command::CheckDatabase { closed, run } => {
                let size = crate::database_size(turn.measure.as_ref().ok_or_else(unavailable)?)?;
                let snapshot = db
                    .read(|tx| {
                        lifecycle::gate(tx, &key, closed)?;
                        crate::delivery::sample(tx, &key, size, counts, run.filter(|_| !closed), now)
                    })
                    .map_err(|_| unavailable())?;
                json(snapshot)
            }
            Command::Listen(readers) => json(stream::pages(db, &key, readers, |user, token| {
                calls.record(db, user, token, now);
            })?),
            Command::Probe => json(db.read(|tx| lifecycle::probe(tx, &key))?),
            Command::Initialize { owner, name } => {
                db.write(|tx, out| lifecycle::initialize(tx, out, &key, &owner, &name, now), |_| {})?;
                Ok(Value::Null)
            }
            Command::Advance { closed } => json(db.write(
                |tx, _| {
                    lifecycle::advance(tx, &key, closed)?;
                    closed.then(|| lifecycle::projection(tx)).transpose()
                },
                |_| {},
            )?),
            Command::Reconcile { closed, names } => json(db.write(
                |tx, out| {
                    lifecycle::gate(tx, &key, closed)?;
                    membership::settle(tx, out, &names.into(), None)?;
                    lifecycle::projection(tx)
                },
                |_| {},
            )?),
            Command::Mine { uid, warning } => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                let warning = warning.and_then(|down| crate::delivery::warning(tx, &key, counts, now, down).ok());
                Ok((membership::mine(tx, &uid, key.id, key.address)?, warning))
            })?),
            Command::DeliveryWarning(down) => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                crate::delivery::warning(tx, &key, counts, now, down)
            })?),
            Command::HandleOfBot { uid, handle } => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::handle_of_bot(tx, &uid, &handle)
            })?),
            Command::Invite { hash, uid } => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::show_invite(tx, &hash, now, uid.as_ref())
            })?),
            Command::Registration { hash, site, op, valid } => {
                let row = row::find(&op).ok_or_else(unavailable)?;
                let page = format!("{site}/{}/settings/tokens", key.address);
                let caller = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    store::token_caller(tx, key.id, Some(&page), &hash, now)
                })?;
                // A foreign token is anonymous here. A local token must have the right to write.
                let asks = Asks { account: None, caller };
                // Server already charged the address for this registration step.
                if let Some(caller) = &asks.caller
                    && let Some(token) = caller.token()
                {
                    calls.record(db, caller.id, token, now);
                }
                access::key_opens(&asks, &row, None)?;
                json(asks.caller.as_ref().map(|caller| (caller.id, valid && self.touch_token(caller, now))))
            }
            Command::MayJoin { hash, handle } => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::may_join(tx, &hash, &handle, now)
            })?),
            Command::Join { hash, person, names } => json(db.write(
                |tx, out| {
                    lifecycle::gate(tx, &key, false)?;
                    membership::bring_in(tx, out, &hash, &person, &names.into(), now)?;
                    let joined =
                        membership::mine(tx, &person.uid, key.id, key.address)?.ok_or_else(identity::no_workspace)?;
                    Ok((joined, lifecycle::projection(tx)?))
                },
                |_| {},
            )?),
            Command::Send { principal, fields, looking } => {
                let asks = db.read(|tx| principal.recheck(tx, &key, None, now))?;
                let row = row::find("message.send").ok_or_else(unavailable)?;
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, &row, Some(&fields))?;
                let caller = asks.caller()?;
                let result = send_message(db, &key, caller, fields, now, Some(&looking)).map(|(message, notes)| {
                    turn.pushes(notes);
                    message
                });
                let not_noted = self.touch_token(caller, now);
                json(CommitReply::new(result, not_noted, turn.waited_ms))
            }
            Command::CheckScope { hash } => {
                // A finished answer survives grant loss. Only a current token has a bucket and call history.
                let principal = Principal::Bearer(hash);
                if let Some(caller) = db.read(|tx| principal.identify(tx, &key, None, now))? {
                    let (caller, now) = principal.after_guard(db, &key, None, caller, turn).await?;
                    let asks = Asks { account: None, caller: Some(caller) };
                    let caller = asks.caller()?;
                    db.charge(&asks, Limit::Others, now)?;
                    calls.record(db, caller.id, caller.token().ok_or_else(unavailable)?, now);
                    return Ok(Value::Bool(true));
                }
                Ok(Value::Bool(false))
            }
            Command::PrepareApproval { principal, op, site, valid } => {
                let page = matches!(principal, Principal::Bearer(_))
                    .then(|| format!("{site}/{}/settings/tokens", key.address));
                let mut asks = db.read(|tx| principal.recheck(tx, &key, page.as_deref(), now))?;
                let mut now = now;
                if matches!(principal, Principal::Bearer(_)) {
                    let caller = asks.caller.take().ok_or_else(identity::sign_in_first)?;
                    let (current, checked) = principal.after_guard(db, &key, page.as_deref(), caller, turn).await?;
                    asks.caller = Some(current);
                    now = checked;
                }
                json((self.prepare_approval(&calls, asks, &op, valid, now)?, turn.waited_ms.map(|n| n as i64)))
            }
            Command::CheckApproval { authority, input } => json(db.read(|tx| {
                let caller = authority.check(tx, &key, now)?;
                // An unavailable requester ends the question. A refusal of the target is its answer.
                Ok(input.map(|input| input.look(tx, &caller, now).map_err(ApiError::from)))
            })?),
            Command::Create { authority, session, creation: mutation } => {
                json(authority.apply(self, &key, session, mutation, now)?)
            }
            Command::CheckRoleLoss(target) => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                Ok(store::user_of_account(tx, &target.uid)? == Some((target.user, target.role))
                    && !store::has_manage_token(tx, target.user)?)
            })?),
            Command::ConfirmToken { authority, id, hash } => json(db.read(|tx| {
                let requester = authority.check(tx, &key, now)?;
                store::check_new_token(tx, id, &hash)?;
                match requester.token() {
                    None => Ok(None),
                    Some(id) => store::management_deadline(tx, id, now)?
                        .map(Some)
                        .ok_or_else(|| moot_server::questions::page_over().into()),
                }
            })?),
            Command::UndoToken { id, hash } => json(db.write(
                |tx, _| {
                    lifecycle::gate(tx, &key, false)?;
                    store::undo_unissued_token(tx, id, &hash)
                },
                |_| {},
            )?),
            Command::Call {
                principal,
                site,
                op,
                content_type,
                body,
                notify,
                oversized,
                max_upload,
                staged,
                bytes,
                granted,
                stream,
                initial,
            } => {
                let row = row::find(&op).ok_or_else(|| row::no_operation(&op))?;
                if row.scope != Scope::Workspace {
                    return Err(row::elsewhere(&row));
                }
                let page = matches!(principal, Principal::Bearer(_))
                    .then(|| format!("{site}/{}/settings/tokens", key.address));
                let Some(caller) = db.read(|tx| principal.identify(tx, &key, page.as_deref(), now))? else {
                    if granted.is_some() {
                        return Err(addresses::ended());
                    }
                    if matches!(principal, Principal::Bearer(_)) {
                        return Err(identity::sign_in_first());
                    }
                    return no_membership();
                };
                // Only a verified caller can arm cleanup. No SQL transaction spans this wait.
                let (caller, now) = if initial
                    && bytes.is_none()
                    // Ordered unsubscribe prearms before the handoff fence.
                    && row.id != "push.unsubscribe"
                    && (caller.token().is_some()
                        || row.limit != Limit::Others
                        // Leaving a public channel via remove_member is noted without a Commit turn.
                        || row.id == "channel.remove_member"
                        || (row.on_top != Some(Limit::Destroys) && (row.on_top.is_some() || row.noting().is_some()))
                        || stream.is_some())
                {
                    principal.after_guard(db, &key, page.as_deref(), caller, turn).await?
                } else {
                    (caller, now)
                };
                let asks = Asks { account: None, caller: Some(caller) };
                let caller = asks.caller()?;
                // JSON admission counts once. Neither keyed downloads nor rechecks take another allowance.
                if initial && stream.is_none() && bytes.is_none() {
                    db.charge_call(&asks, &row, now)?;
                }
                if initial
                    && stream.is_none()
                    && granted.is_none()
                    && let Some(token) = caller.token()
                {
                    calls.record(db, caller.id, token, now);
                }
                access::admit(&asks, row.who)?;
                if let Some(original) = granted
                    && db.read(|tx| lifecycle::active_membership(tx, caller.id))? != original
                {
                    return Err(addresses::ended());
                }
                let reply = |answer, not_noted| {
                    json(CallReply { answer, member: Some((caller.id, turn.waited_ms.map(|n| n as i64), not_noted)) })
                };
                if let Some(step) = stream {
                    // As on native, count a raw attempt before token rights and header checks.
                    if matches!(*step, Stream::Start { .. }) {
                        db.charge_upload(caller, now)?;
                        if let Some(token) = caller.token() {
                            calls.record(db, caller.id, token, now);
                        }
                    }
                    access::key_opens(&asks, &row, None)?;
                    let answer = streamed_upload(db, key, caller, *step, staged.map(|s| *s), max_upload);
                    let failed = initial && granted.is_none() && self.touch_token(caller, now);
                    return reply(answer.map(CallResult::Answer), failed);
                }
                let input = match bytes {
                    Some(route) => Ok(serde_json::json!({"file_id": route.id.ok_or_else(attachments::gone)?})),
                    None => operation_input(content_type.as_deref(), body.as_deref(), oversized),
                };
                access::key_opens(&asks, &row, input.as_ref().ok())?;
                let fields = Value::Object(input::fields(&row, input?)?);
                if matches!(
                    row.id,
                    "user.update" | "workspace.update" | "user.create_bot" | "user.deactivate" | "user.reactivate"
                ) {
                    let pending = Pending::prepare(self, &asks, &row, fields, now);
                    let failed = pending.is_err() && self.touch_token(caller, now);
                    return reply(pending, failed);
                }
                if row.on_top == Some(Limit::Destroys) {
                    let answer = Checked::prepare(self, &key, &principal, &asks, &row, fields, now);
                    // A self-revoke must compare the same last-used line on both turns.
                    let failed = !matches!(answer, Ok(CallResult::Commit(_))) && self.touch_token(caller, now);
                    return reply(answer, failed);
                }
                if notify && row.id == "message.send" {
                    return reply(Ok(CallResult::Notify(fields)), false);
                }
                let make = |tx: &store::Transaction, _: &mut store::Out| tx.charge_makes(caller, now);
                // The inner result distinguishes a handler failure from refusal before admission.
                let answer = (|| match row.id {
                    "workspace.list_actions" => {
                        let page = ActionPage::of(input::read(fields)?)?;
                        json(db.read(|tx| page.workspace(tx, caller, now))?)
                    }
                    "token.list" => {
                        let input = input::read(fields)?;
                        let (user, mut list) =
                            db.read(|tx| moot_server::workspace_tokens::list(tx, caller, input, now))?;
                        calls.fill(user, &mut list.items, now);
                        json(list)
                    }
                    "invite.list" => {
                        let _: moot_api::Nothing = input::read(fields)?;
                        json(db.read(|tx| invitations::list(tx, caller, now))?)
                    }
                    "channel.create" => {
                        let create = chat::create(caller.id, input::read(fields)?, now, make)?;
                        json(db.write(create, |_| {})?)
                    }
                    "dm.open" => {
                        let open = chat::open_dm(caller.id, input::read(fields)?, now, make)?;
                        json(db.write(open, |_| {})?)
                    }
                    "message.send" => send_message(db, &key, caller, fields, now, None).map(|(message, _)| message),
                    "message.react" | "message.unreact" => {
                        let change = if row.id == "message.react" {
                            history::Reaction::Add(now)
                        } else {
                            history::Reaction::Remove
                        };
                        let react = history::react(caller.id, input::read(fields)?, change)?;
                        json(db.write(react, |_| {})?)
                    }
                    "message.list" => {
                        let input = input::read(fields)?;
                        json(db.read(|tx| history::list(tx, caller.id, input))?)
                    }
                    "message.show" => {
                        let input: moot_api::OneMessage = input::read(fields)?;
                        json(db.read(|tx| history::show(tx, caller.id, input.message_id))?)
                    }
                    "message.search" => {
                        let search = history::search(caller.id, input::read(fields)?, now)?;
                        json(db.read(search)?)
                    }
                    "client.boot" => {
                        let _: moot_api::Nothing = input::read(fields)?;
                        json(db.read(|tx| membership::boot(tx, caller.id, Vec::new(), max_upload))?)
                    }
                    "typing.start" => {
                        let chat = input::read(fields)?;
                        let (body, users) = db.read(|tx| chat::typing(tx, caller.id, chat))?;
                        let frame = store::Frame::passing(now, body, None)?.text;
                        turn.signal = Some(Signal::Typing { users, frame });
                        json(moot_api::Done {})
                    }
                    "presence.set" => {
                        let state: moot_api::SetPresence = input::read(fields)?;
                        db.read(|tx| access::people_only(tx, caller.id))?;
                        let session = match caller.key {
                            identity::Key::Session(id) => Some(id),
                            identity::Key::Token(_) => None,
                        };
                        turn.signal = Some(Signal::Presence {
                            key: key.clone(),
                            user: caller.id,
                            session,
                            token: caller.token(),
                            active: state.state == moot_api::Presence::Active,
                        });
                        json(moot_api::Done {})
                    }
                    "event.list" => {
                        let input: ListEvents = input::read(fields)?;
                        json(db.read(|tx| store::list_events(tx, caller.id, input))?)
                    }
                    "user.list" => json(db.read(membership::list_users(input::read(fields)?)?)?),
                    "user.show" => {
                        let input = input::read(fields)?;
                        json(db.read(|tx| membership::show_user(tx, input))?)
                    }
                    "channel.update" => {
                        let update = chat::update(caller.id, input::read(fields)?)?;
                        json(db.write(update, |_| {})?)
                    }
                    "channel.join" => {
                        let input = input::read(fields)?;
                        json(db.write(|tx, out| chat::join(tx, out, caller.id, input, now), |_| {})?)
                    }
                    "channel.unarchive" => {
                        let input = input::read(fields)?;
                        let actor = asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None)?;
                        json(db.write(|tx, out| chat::unarchive(tx, out, caller.id, input, actor), |_| {})?)
                    }
                    "channel.list" => json(db.read(chat::list(caller.id, input::read(fields)?)?)?),
                    "channel.list_members" => json(db.read(chat::list_members(caller.id, input::read(fields)?)?)?),
                    "channel.mark_read" => {
                        let input = input::read(fields)?;
                        json(db.write(|tx, out| chat::mark_read(tx, out, caller.id, input), |_| {})?)
                    }
                    "channel.set_notify" => {
                        let input = input::read(fields)?;
                        json(db.write(|tx, out| chat::set_notify(tx, out, caller.id, input), |_| {})?)
                    }
                    "channel.show" => {
                        let chat: OneChat = input::read(fields)?;
                        json(db.read(|tx| membership::show_channel(tx, &chat.channel, caller.id))?)
                    }
                    "push.key" => {
                        let private = db.read(store::push_key)?;
                        json(push_protocol::public_key(private.as_deref()).map_err(|_| store::Error::Value)?)
                    }
                    "push.unsubscribe" => {
                        let input = input::read(fields)?;
                        json(db.write(|tx, _| push_protocol::unsubscribe(tx, caller.id, input), |_| {})?)
                    }
                    "webhook.list" => {
                        let mut list = db.read(|tx| webhooks::list(tx, caller, now))?;
                        arrivals(counts, incarnation(&key), |hooks| {
                            hooks.retain(|id, minutes| {
                                let Some(item) = list.items.iter_mut().find(|hook| hook.id == *id) else {
                                    return false;
                                };
                                item.last_hour = minutes.last_hour(webhook_now);
                                true
                            });
                        });
                        json(list)
                    }
                    "file.show" => {
                        let file: OneFile = input::read(fields)?;
                        let id = exact_id(file.file_id, attachments::gone)?;
                        json(db.read(|tx| attachments::find(tx, caller.id, id))?.0)
                    }
                    "file.download" => source(db, key.clone(), caller, input::read(fields)?),
                    "file.upload" => {
                        inline_upload(db, key.clone(), caller, input::read(fields)?, staged.map(|s| *s), max_upload)
                    }
                    _ => Err(unavailable()),
                })();
                let failed = initial && granted.is_none() && self.touch_token(caller, now);
                reply(answer.map(CallResult::Answer), failed)
            }
            Command::Directory { principal, pending, of_an_account } => {
                json(pending.commit(self, &key, principal, of_an_account, now, turn.waited_ms))
            }
            Command::Commit { principal, op, checked } => {
                let row = row::find(&op).ok_or_else(unavailable)?;
                // Keep an explicit refusal distinct from transport loss.
                let target = checked.revoking;
                let hook = (op == "webhook.delete").then(|| checked.webhook()).flatten();
                let result = checked.commit(self, &key, &principal, &row, now, turn.waited_ms);
                if result.answer.is_ok()
                    && let Some(target) = target
                {
                    calls.remove(target);
                }
                if result.answer.is_ok()
                    && let Some(id) = hook
                {
                    self.forget_hook(counts, &key, id);
                    arrivals(counts, incarnation(&key), |hooks| {
                        hooks.remove(&id);
                    });
                }
                json(result)
            }
            Command::SameMember(original) => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                Ok(!store::is_deactivated(tx, original.user)?
                    && lifecycle::active_membership(tx, original.user)? == original)
            })?),
            Command::TokenWorks(target) => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                Ok(store::listening(tx, target.token, target.user, now)?.is_some())
            })?),
            Command::Stage { name, digest } => {
                json(db.write(|tx, _| upload_cleanup::stage(tx, &key, &name, &digest, now), |_| {})?)
            }
            Command::Discarded { name, intent } => {
                json(db.write(|tx, _| upload_cleanup::consume(tx, &key, &name, intent), |_| {})?)
            }
            Command::VerifyPurge | Command::Forget => {
                db.write(|tx, _| lifecycle::seal(tx, &key), |_| {})?;
                Ok(Value::Null)
            }
        }
    }
}

fn send_message(
    db: &Store,
    key: &Key,
    caller: &Caller,
    fields: Value,
    now: Time,
    looking: Option<&[i64]>,
) -> Result<(Value, store::push_queue::Notes), ApiError> {
    let send = history::send(caller.id, input::read(fields)?, now, |tx, _| tx.charge_makes(caller, now))?;
    let (message, notes) = db.write(
        |tx, out| {
            let (message, created) = send(tx, out)?;
            let notes = if created && let Some(looking) = looking {
                store::push_queue::enqueue(tx, key, message.id, looking)?
            } else {
                Default::default()
            };
            Ok((message, notes))
        },
        |_| {},
    )?;
    Ok((json(message)?, notes))
}

// An out-of-range id cannot name a Worker row. Never round it to a neighbour in SQL.
fn exact_id(id: i64, gone: fn() -> ApiError) -> Result<i64, ApiError> {
    if id.unsigned_abs() > js_sys::Number::MAX_SAFE_INTEGER as u64 { Err(gone()) } else { Ok(id) }
}

fn source(db: &Store, key: Key, caller: &Caller, input: DownloadFile) -> Result<Value, ApiError> {
    let id = exact_id(input.file_id, attachments::gone)?;
    let user = caller.id;
    let (membership, account, file, digest, name) = db.read(|tx| {
        let membership = lifecycle::active_membership(tx, user)?;
        let (file, digest) = attachments::find(tx, user, id)?;
        if !download::valid_digest(&digest) {
            return Err(attachments::gone().into());
        }
        if input.inline {
            download::check_inline(&file)?;
        }
        let name = uploads::key(tx, &digest)?.filter(|s| download::valid_digest(s)).ok_or_else(attachments::gone)?;
        Ok((membership, transfer_account(tx, caller)?, file, digest, name))
    })?;
    if file.size == 0 || file.size > js_sys::Number::MAX_SAFE_INTEGER as u64 {
        return Err(unavailable());
    }
    json(Source { key, membership, account, file, digest, name, inline: input.inline })
}

fn inline_upload(
    db: &Store,
    key: Key,
    caller: &Caller,
    input: UploadFile,
    staged: Option<Staged>,
    max_upload: u64,
) -> Result<Value, ApiError> {
    let me = caller.id;
    let (coming, content) = upload::split(input);
    let Some(content) = content else {
        let membership = db.read(|tx| lifecycle::active_membership(tx, me))?;
        return json(Prepared::Address(Owner { key, membership }, coming));
    };
    if staged.is_none() {
        db.charge_upload(caller, Clock.now())?;
    }
    let bytes = upload::decoded(&content)?;
    if bytes.len() as u64 > max_upload {
        return Err(upload::too_big(&coming.name, max_upload));
    }
    let file = coming.inline(&bytes);
    let Some(staged) = staged else {
        let plan = plan(db, key, caller, file.size, file.sha256)?;
        // Canonical base64 transports only bytes accepted by the shared Rust decoder.
        let content = String::from(Uint8Array::from(bytes.as_slice()).to_base64());
        return json(Prepared::Inline(plan, content));
    };
    json(publish(db, key, me, file, staged)?.map(upload::uploaded))
}

fn streamed_upload(
    db: &Store,
    key: Key,
    caller: &Caller,
    step: Stream,
    staged: Option<Staged>,
    max_upload: u64,
) -> Result<Value, ApiError> {
    let me = caller.id;
    match step {
        Stream::Start { length } => {
            // For a known length, avoid a doomed write. Report the refusal only after
            // the slot and header checks, in the same order as for an unknown length.
            let (membership, account, quota) = db.read(|tx| {
                let membership = lifecycle::active_membership(tx, me)?;
                let quota = length
                    .filter(|n| (1..=max_upload).contains(n))
                    .map_or(Ok(()), |size| store::check_upload_size(tx, me, size))
                    .map_err(ApiError::from);
                Ok((membership, transfer_account(tx, caller)?, quota))
            })?;
            json((Owner { key, membership }, account, quota))
        }
        Stream::Check { membership } => {
            if db.read(|tx| lifecycle::active_membership(tx, me))? != membership {
                return Err(identity::no_workspace());
            }
            Ok(Value::Bool(true))
        }
        Stream::Inspect { membership, size, digest } => {
            let plan = plan(db, key, caller, size, digest)?;
            if membership != plan.membership {
                return Err(identity::no_workspace());
            }
            json(plan)
        }
        Stream::Publish { coming, head, size } => {
            let staged = staged.ok_or_else(unavailable)?;
            let file = coming.complete(&head, size, staged.plan.digest.clone());
            json(publish(db, key, me, file, staged)?)
        }
    }
}

// A bot has no account. Charge its token to the person who issued it.
fn transfer_account(tx: &store::Transaction, caller: &Caller) -> store::Result<Uid> {
    let user = if caller.is_bot {
        let id = caller.token().ok_or_else(identity::sign_in_first)?;
        store::token(tx, id, store::View { now: Clock.now(), mine: None })?.created_by
    } else {
        caller.id
    };
    Ok(store::uid_of(tx, user)?.ok_or_else(identity::sign_in_first)?)
}

fn plan(db: &Store, key: Key, caller: &Caller, size: u64, digest: String) -> Result<UploadPlan, ApiError> {
    let (membership, account, checked) = db.read(|tx| {
        store::check_upload_size(tx, caller.id, size)?;
        Ok((lifecycle::active_membership(tx, caller.id)?, transfer_account(tx, caller)?, uploads::key(tx, &digest)?))
    })?;
    Ok(UploadPlan { account, key, membership, digest, checked })
}

fn publish(db: &Store, key: Key, me: i64, file: store::NewFile, staged: Staged) -> Result<Option<File>, ApiError> {
    let Staged { plan, name, intent } = staged;
    if key != plan.key || me != plan.membership.user {
        return Err(identity::no_workspace());
    }
    if file.sha256 != plan.digest {
        return Err(unavailable());
    }
    let object = if plan.checked.as_ref() == Some(&name) {
        uploads::Object::Shared(name)
    } else {
        uploads::Object::Fresh { name, missing: plan.checked }
    };
    let kept = db.write(
        |tx, _| {
            lifecycle::gate(tx, &plan.key, false)?;
            if lifecycle::active_membership(tx, me)? != plan.membership {
                return Err(identity::no_workspace().into());
            }
            let fresh = if let uploads::Object::Fresh { name, .. } = &object {
                let id = intent.ok_or(store::Error::Value)?;
                if !upload_cleanup::staged(tx, &key, name, &file.sha256, id)? {
                    return Ok(None);
                }
                Some((name, id))
            } else {
                None
            };
            let kept = uploads::record(tx, me, &file, &object, Clock.now())?;
            if kept.is_some()
                && let Some((name, id)) = fresh
            {
                upload_cleanup::consume(tx, &key, name, id)?;
            }
            Ok(kept)
        },
        |_| {},
    )?;
    // None is a confirmed stale generation, distinct from a lost commit reply.
    Ok(kept)
}
