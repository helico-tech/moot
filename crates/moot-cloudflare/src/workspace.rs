//! Private messages from Server. A browser never gets to supply a principal, object id or command.
mod confirm;
mod directory;
pub use confirm::Checked;
pub use directory::Pending;
use js_sys::Uint8Array;
use moot_api::{ApiError, DownloadFile, File, May, OneChat, OneFile, Scope, Time, UploadFile};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Store, Uid,
    lifecycle::{self, Key, Membership},
    upload_cleanup, uploads,
};
use moot_server::{Clock, access, addresses, attachments, download, input, row, upload};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::Database;
use crate::server::{json, unavailable};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Principal {
    Session { uid: Uid, id: i64, used_at: Option<Time> },
    Bearer([u8; 32]),
}

impl Principal {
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
            Self::Session { uid, id, used_at } => Ok(store::user_of_account(tx, uid)?.map(|(user, role)| {
                Caller::new(user, key.id, role, identity::Key::Session(*id), May::Manage, *used_at)
            })),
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
    pub membership: Membership,
    pub file: File,
    pub digest: String,
    pub name: String,
    pub inline: bool,
}

#[derive(Serialize, Deserialize)]
pub enum Command {
    Probe,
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
    Mine(Uid),
    Invite {
        hash: [u8; 32],
        uid: Option<Uid>,
    },
    Join {
        hash: [u8; 32],
        person: Person,
        names: Names,
    },
    Call {
        principal: Principal,
        site: String,
        op: String,
        content_type: Option<String>,
        body: Option<String>,
        oversized: bool,
        bytes: Option<ByteAccess>,
        granted: Option<Membership>,
        initial: bool,
        stream: Option<Box<Stream>>,
        staged: Option<Box<Staged>>,
    },
    Directory {
        principal: Principal,
        pending: Box<Pending>,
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
    VerifyPurge,
    Forget,
}

/// Private RPC result, separate from anything an operation can return.
#[derive(Serialize, Deserialize)]
pub enum CallResult {
    Answer(Value),
    Commit(Checked),
    Directory(Box<Pending>),
    NoMembership,
}

#[wasm_bindgen]
impl Database {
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

    /// A typed reply or a redacted error. Never let a driver exception cross the binding.
    pub fn receive(&self, message: &str, push: Option<Vec<u8>>) -> Result<String, JsError> {
        let result = serde_json::from_str(message)
            .map_err(|_| unavailable())
            .and_then(|(key, command)| self.apply(key, command, push));
        serde_json::to_string(&result).map_err(|_| JsError::new("Invalid workspace response"))
    }
}

impl Database {
    fn apply(&self, key: Key, command: Command, push: Option<Vec<u8>>) -> Result<Value, ApiError> {
        let db = &self.0;
        if db.kind() != Kind::Workspace {
            return Err(unavailable());
        }
        let now = Clock.now();
        if key.id == 0 {
            // Do the same indexed lookup for a missing address, but never accept a result.
            db.read(|tx| match command {
                Command::Call { principal: Principal::Session { uid, .. }, .. } => {
                    store::user_of_account(tx, &uid)?;
                    Ok(())
                }
                Command::Call { principal: Principal::Bearer(hash), .. } => {
                    store::token_caller(tx, 0, None, &hash, now)?;
                    Err(identity::sign_in_first().into())
                }
                Command::Invite { hash, .. } => {
                    store::find_invite(tx, &hash, now)?;
                    Err(store::Error::WrongSchema)
                }
                _ => Err(store::Error::WrongSchema),
            })?;
            return json(Ok::<_, ApiError>(CallResult::NoMembership));
        }
        match command {
            Command::Probe => json(db.read(|tx| lifecycle::probe(tx, &key))?),
            Command::Initialize { owner, name } => {
                let push: [u8; 32] = push.and_then(|bytes| bytes.try_into().ok()).ok_or_else(unavailable)?;
                db.write(|tx, out| lifecycle::initialize(tx, out, &key, &owner, &name, now, &push), |_| {})?;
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
            Command::Mine(uid) => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::mine(tx, &uid, key.id, key.address)
            })?),
            Command::Invite { hash, uid } => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::show_invite(tx, &hash, now, uid.as_ref())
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
            Command::Call {
                principal,
                site,
                op,
                content_type,
                body,
                oversized,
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
                    return json(Ok::<_, ApiError>(CallResult::NoMembership));
                };
                let asks = Asks { account: None, caller: Some(caller) };
                // Server counted ordinary sessions. Only Workspace knows the token owner.
                if initial
                    && (matches!(row.id, "file.upload" | "user.update") || Checked::handles(row.id))
                    && stream.is_none()
                {
                    db.charge(&asks, row.limit, now)?;
                }
                access::admit(&asks, row.who)?;
                let caller = asks.caller()?;
                if let Some(original) = granted
                    && db.read(|tx| lifecycle::active_membership(tx, caller.id))? != original
                {
                    return Err(addresses::ended());
                }
                let answer = if let Some(step) = stream {
                    // As on native, count a raw attempt before token rights and header checks.
                    if matches!(*step, Stream::Start { .. }) {
                        db.charge_upload(caller, now)?;
                    }
                    access::key_opens(&asks, &row, None)?;
                    streamed_upload(db, key, caller.id, *step, staged.map(|s| *s)).map(CallResult::Answer)
                } else {
                    let input = match bytes {
                        Some(route) => Ok(serde_json::json!({"file_id": route.id.ok_or_else(attachments::gone)?})),
                        None if oversized => Err(input::too_large()),
                        None => body
                            .ok_or_else(input::broke_off)
                            .and_then(|b| input::json(content_type.as_deref(), b.as_bytes())),
                    };
                    access::key_opens(&asks, &row, input.as_ref().ok())?;
                    let fields = Value::Object(input::fields(&row, input?)?);
                    if row.id == "user.update" {
                        Pending::prepare(self, caller, fields)
                    } else if Checked::handles(row.id) {
                        Checked::prepare(self, &asks, &row, fields, now)
                    } else {
                        // The inner result distinguishes a handler failure from refusal before admission.
                        (|| match row.id {
                            "channel.show" => {
                                let chat: OneChat = input::read(fields)?;
                                json(db.read(|tx| membership::show_channel(tx, &chat.channel, caller.id))?)
                            }
                            "file.show" => {
                                let file: OneFile = input::read(fields)?;
                                let id = exact_id(file.file_id, attachments::gone)?;
                                json(db.read(|tx| attachments::find(tx, caller.id, id))?.0)
                            }
                            "file.download" => source(db, key, caller.id, input::read(fields)?),
                            "file.upload" => inline_upload(db, key, caller, input::read(fields)?, staged.map(|s| *s)),
                            _ => Err(unavailable()),
                        })()
                        .map(CallResult::Answer)
                    }
                };
                if initial
                    && granted.is_none()
                    && let Some(id) = caller.token()
                {
                    let before = Time(now.0 - identity::HOUR);
                    if caller.used_at.is_none_or(|at| at.0 <= before.0) {
                        let _ = db.write(|tx, _| store::use_token(tx, id, now, before), |_| {});
                    }
                }
                json(answer)
            }
            Command::Directory { principal, pending, of_an_account } => {
                json(pending.commit(self, &key, principal, of_an_account, now))
            }
            Command::Commit { principal, op, checked } => {
                let row = row::find(&op).ok_or_else(unavailable)?;
                json(checked.commit(self, &key, &principal, &row, now))
            }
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

// An out-of-range id cannot name a Worker row. Never round it to a neighbour in SQL.
fn exact_id(id: i64, gone: fn() -> ApiError) -> Result<i64, ApiError> {
    if id.unsigned_abs() > js_sys::Number::MAX_SAFE_INTEGER as u64 { Err(gone()) } else { Ok(id) }
}

fn source(db: &Store, key: Key, user: i64, input: DownloadFile) -> Result<Value, ApiError> {
    let id = exact_id(input.file_id, attachments::gone)?;
    let (membership, file, digest, name) = db.read(|tx| {
        let membership = lifecycle::active_membership(tx, user)?;
        let (file, digest) = attachments::find(tx, user, id)?;
        if !download::valid_digest(&digest) {
            return Err(attachments::gone().into());
        }
        if input.inline {
            download::check_inline(&file)?;
        }
        let name = uploads::key(tx, &digest)?.filter(|s| download::valid_digest(s)).ok_or_else(attachments::gone)?;
        Ok((membership, file, digest, name))
    })?;
    if file.size == 0 || file.size > js_sys::Number::MAX_SAFE_INTEGER as u64 {
        return Err(unavailable());
    }
    json(Source { key, membership, file, digest, name, inline: input.inline })
}

fn inline_upload(
    db: &Store,
    key: Key,
    caller: &Caller,
    input: UploadFile,
    staged: Option<Staged>,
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
    let file = coming.inline(&bytes);
    let Some(staged) = staged else {
        let plan = plan(db, key, me, file.size, file.sha256)?;
        // Canonical base64 transports only bytes accepted by the shared Rust decoder.
        let content = String::from(Uint8Array::from(bytes.as_slice()).to_base64());
        return json(Prepared::Inline(plan, content));
    };
    json(publish(db, key, me, file, staged)?.map(upload::uploaded))
}

fn streamed_upload(db: &Store, key: Key, me: i64, step: Stream, staged: Option<Staged>) -> Result<Value, ApiError> {
    match step {
        Stream::Start { length } => {
            // For a known length, avoid a doomed write. Report the refusal only after
            // the slot and header checks, in the same order as for an unknown length.
            let (membership, quota) = db.read(|tx| {
                let membership = lifecycle::active_membership(tx, me)?;
                let quota = length
                    .filter(|n| (1..=upload::DEFAULT_LIMIT).contains(n))
                    .map_or(Ok(()), |size| store::check_upload_size(tx, me, size))
                    .map_err(ApiError::from);
                Ok((membership, quota))
            })?;
            json((Owner { key, membership }, quota))
        }
        Stream::Inspect { membership, size, digest } => {
            let plan = plan(db, key, me, size, digest)?;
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

fn plan(db: &Store, key: Key, me: i64, size: u64, digest: String) -> Result<UploadPlan, ApiError> {
    let (membership, checked) = db.read(|tx| {
        store::check_upload_size(tx, me, size)?;
        Ok((lifecycle::active_membership(tx, me)?, uploads::key(tx, &digest)?))
    })?;
    Ok(UploadPlan { key, membership, digest, checked })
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
