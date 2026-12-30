//! Private messages from Server. A browser never gets to supply a principal, object id or command.
use js_sys::Uint8Array;
use moot_api::{ApiError, DownloadFile, File, May, OneChat, OneFile, Scope, Time, UploadFile};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Store, Uid,
    lifecycle::{self, Key, Membership},
    uploads,
};
use moot_server::{Clock, access, addresses, attachments, download, input, row, upload};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::Database;
use crate::server::{json, unavailable};

#[derive(Serialize, Deserialize)]
pub enum Principal {
    Session { uid: Uid, id: i64, used_at: Option<Time> },
    Bearer([u8; 32]),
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

/// Private return from the workspace. The same request has to pass admission again after R2.
#[derive(Serialize, Deserialize)]
struct UploadPlan {
    key: Key,
    membership: Membership,
    digest: String,
    checked: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Staged {
    plan: UploadPlan,
    name: String,
}

impl Staged {
    pub fn belongs_to(&self, key: &Key) -> bool {
        &self.plan.key == key
    }
}

#[derive(Serialize, Deserialize)]
pub struct ByteAccess {
    pub id: Option<i64>,
    pub granted: Option<Membership>,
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
        bytes: Option<ByteAccess>,
        staged: Option<Box<Staged>>,
    },
    VerifyPurge,
    Forget,
}

#[wasm_bindgen]
impl Database {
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
            return db
                .read(|tx| match command {
                    Command::Call { principal: Principal::Session { uid, .. }, .. } => {
                        store::user_of_account(tx, &uid)?;
                        Err(identity::no_workspace().into())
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
                })
                .map_err(Into::into);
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
            Command::Call { principal, site, op, content_type, body, staged, bytes } => {
                let row = row::find(&op).ok_or_else(|| row::no_operation(&op))?;
                if row.scope != Scope::Workspace {
                    return Err(row::elsewhere(&row));
                }
                let granted = bytes.as_ref().and_then(|b| b.granted);
                let caller = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    match principal {
                        Principal::Session { uid, id, used_at } => {
                            let (user, role) = store::user_of_account(tx, &uid)?.ok_or_else(if granted.is_some() {
                                addresses::ended
                            } else {
                                identity::no_workspace
                            })?;
                            Ok(Caller::new(user, key.id, role, identity::Key::Session(id), May::Manage, used_at))
                        }
                        Principal::Bearer(hash) => {
                            let page = format!("{site}/{}/settings/tokens", key.address);
                            Ok(store::token_caller(tx, key.id, Some(&page), &hash, now)?.ok_or_else(
                                if granted.is_some() { addresses::ended } else { identity::sign_in_first },
                            )?)
                        }
                    }
                })?;
                let asks = Asks { account: None, caller: Some(caller) };
                access::admit(&asks, row.who)?;
                let input = match bytes {
                    Some(route) => Ok(serde_json::json!({"file_id": route.id.ok_or_else(attachments::gone)?})),
                    None => body
                        .ok_or_else(input::broke_off)
                        .and_then(|b| input::json(content_type.as_deref(), b.as_bytes())),
                };
                access::key_opens(&asks, &row, input.as_ref().ok())?;
                let fields = Value::Object(input::fields(&row, input?)?);
                let caller = asks.caller()?;
                // The inner result distinguishes a handler failure from refusal before admission.
                let answer = (|| match row.id {
                    "channel.show" => {
                        let chat: OneChat = input::read(fields)?;
                        json(db.read(|tx| membership::show_channel(tx, &chat.channel, caller.id))?)
                    }
                    "file.show" => {
                        let file: OneFile = input::read(fields)?;
                        let id = file_id(file.file_id)?;
                        json(db.read(|tx| attachments::find(tx, caller.id, id))?.0)
                    }
                    "file.download" => source(db, key, caller.id, granted, input::read(fields)?),
                    "file.upload" => inline_upload(db, key, caller.id, input::read(fields)?, staged.map(|s| *s)),
                    _ => Err(unavailable()),
                })();
                if granted.is_none()
                    && let Some(id) = caller.token()
                {
                    let before = Time(now.0 - identity::HOUR);
                    if caller.used_at.is_none_or(|at| at.0 <= before.0) {
                        let _ = db.write(|tx, _| store::use_token(tx, id, now, before), |_| {});
                    }
                }
                json(answer)
            }
            Command::VerifyPurge | Command::Forget => {
                db.write(|tx, _| lifecycle::seal(tx, &key), |_| {})?;
                Ok(Value::Null)
            }
        }
    }
}

// An out-of-range id cannot name a Worker file. Never round it to a neighbour in SQL.
fn file_id(id: i64) -> Result<i64, ApiError> {
    if id.unsigned_abs() > js_sys::Number::MAX_SAFE_INTEGER as u64 { Err(attachments::gone()) } else { Ok(id) }
}

fn source(
    db: &Store,
    key: Key,
    user: i64,
    granted: Option<Membership>,
    input: DownloadFile,
) -> Result<Value, ApiError> {
    let id = file_id(input.file_id)?;
    let (membership, file, digest, name) = db.read(|tx| {
        let membership = lifecycle::active_membership(tx, user)?;
        if granted.is_some_and(|original| original != membership) {
            return Err(addresses::ended().into());
        }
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

fn inline_upload(db: &Store, key: Key, me: i64, input: UploadFile, staged: Option<Staged>) -> Result<Value, ApiError> {
    let (coming, content) = upload::split(input);
    let bytes = upload::decoded(&content.ok_or_else(unavailable)?)?;
    let file = coming.inline(&bytes);
    let Some(Staged { plan, name }) = staged else {
        let (membership, checked) = db.read(|tx| {
            store::check_upload_size(tx, me, file.size)?;
            Ok((lifecycle::active_membership(tx, me)?, uploads::key(tx, &file.sha256)?))
        })?;
        let plan = UploadPlan { key, membership, digest: file.sha256, checked };
        // Canonical base64 transports only bytes accepted by the shared Rust decoder.
        let content = String::from(Uint8Array::from(bytes.as_slice()).to_base64());
        return json((plan, content));
    };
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
            uploads::record(tx, me, &file, &object, Clock.now())
        },
        |_| {},
    )?;
    // None is a confirmed stale generation, distinct from a lost commit reply.
    json(kept.map(upload::uploaded))
}
