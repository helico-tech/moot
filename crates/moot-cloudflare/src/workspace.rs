//! Private messages from Server. A browser never gets to supply a principal, object id or command.
use moot_api::{ApiError, May, OneChat, Scope, Time};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Uid,
    lifecycle::{self, Key},
};
use moot_server::{Clock, access, input, row};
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

#[derive(Serialize, Deserialize)]
pub enum Command {
    Probe,
    Initialize { owner: Person, name: String },
    Advance { closed: bool },
    Reconcile { closed: bool, names: Names },
    Mine(Uid),
    HandleOfBot { uid: Uid, handle: String },
    Invite { hash: [u8; 32], uid: Option<Uid> },
    Registration { hash: [u8; 32], site: String, op: String, valid: bool },
    MayJoin { hash: [u8; 32], handle: String },
    Join { hash: [u8; 32], person: Person, names: Names },
    Call { principal: Principal, site: String, op: String, content_type: Option<String>, body: String },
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
    fn touch_token(&self, caller: &Caller, now: Time) {
        let before = Time(now.0 - identity::HOUR);
        if let Some(id) = caller.token()
            && caller.used_at.is_none_or(|at| at.0 <= before.0)
        {
            let _ = self.0.write(|tx, _| store::use_token(tx, id, now, before), |_| {});
        }
    }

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
                access::key_opens(&asks, &row, None)?;
                if valid && let Some(caller) = &asks.caller {
                    self.touch_token(caller, now);
                }
                Ok(Value::Null)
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
            Command::Call { principal, site, op, content_type, body } => {
                let row = row::find(&op).ok_or_else(|| row::no_operation(&op))?;
                if row.scope != Scope::Workspace {
                    return Err(row::elsewhere(&row));
                }
                let caller = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    match principal {
                        Principal::Session { uid, id, used_at } => {
                            let (user, role) = store::user_of_account(tx, &uid)?.ok_or_else(identity::no_workspace)?;
                            Ok(Caller::new(user, key.id, role, identity::Key::Session(id), May::Manage, used_at))
                        }
                        Principal::Bearer(hash) => {
                            let page = format!("{site}/{}/settings/tokens", key.address);
                            Ok(store::token_caller(tx, key.id, Some(&page), &hash, now)?
                                .ok_or_else(identity::sign_in_first)?)
                        }
                    }
                })?;
                let asks = Asks { account: None, caller: Some(caller) };
                access::admit(&asks, row.who)?;
                let input = input::json(content_type.as_deref(), body.as_bytes());
                access::key_opens(&asks, &row, input.as_ref().ok())?;
                let fields = Value::Object(input::fields(&row, input?)?);
                let caller = asks.caller()?;
                // The inner result distinguishes a handler failure from refusal before admission.
                let answer = (|| match row.id {
                    "channel.show" => {
                        let chat: OneChat = input::read(fields)?;
                        json(db.read(|tx| membership::show_channel(tx, &chat.channel, caller.id))?)
                    }
                    _ => Err(unavailable()),
                })();
                self.touch_token(caller, now);
                json(answer)
            }
            Command::VerifyPurge | Command::Forget => {
                db.write(|tx, _| lifecycle::seal(tx, &key), |_| {})?;
                Ok(Value::Null)
            }
        }
    }
}
