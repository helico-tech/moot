//! Private messages from Server. A browser never gets to supply a principal, object id or command.
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{ApiError, Limit, May, OneChat, Scope, Time};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Uid,
    lifecycle::{self, Key},
};
use moot_server::{ActionPage, Clock, access, input, row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::Database;
use crate::server::{json, operation_input, unavailable};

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
    #[cfg(feature = "worker-checks")]
    CheckDatabase {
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
        #[serde(default)]
        oversized: bool,
    },
    VerifyPurge,
    Forget,
}

#[wasm_bindgen]
impl Database {
    /// One contributor to the Workspace alarm. Return an absolute UTC deadline or no work.
    pub fn workspace_expiry(&self, cleanup: bool) -> Result<Option<f64>, JsValue> {
        self.0
            .workspace_expiry(Clock.now(), cleanup)
            .map(|next| next.map(|at| at.0 as f64))
            .map_err(|_| JsValue::UNDEFINED)
    }

    /// A typed reply or a redacted error. Never let a driver exception cross the binding.
    pub fn receive(
        &self,
        message: &str,
        push: Option<Vec<u8>>,
        prearm: Function,
        measure: Option<Function>,
        waited_ms: Option<f64>,
    ) -> Promise {
        let db = Database(self.0.clone());
        let message = serde_json::from_str(message);
        future_to_promise(async move {
            let result = match message {
                Ok((key, command)) => db.apply(key, command, push, prearm, measure, waited_ms).await,
                Err(_) => Err(unavailable()),
            };
            // Admission is not implied by an RPC success: a membership lookup may return None.
            let authorized = matches!(result, Ok((true, _)));
            let reply = serde_json::to_string(&result.map(|(_, reply)| reply)).map_err(|_| JsValue::UNDEFINED)?;
            Ok(js_sys::Array::of2(&authorized.into(), &reply.into()).into())
        })
    }
}

fn authorized(value: impl Serialize) -> Result<(bool, Value), ApiError> {
    Ok((true, json(value)?))
}

impl Database {
    async fn apply(
        &self,
        key: Key,
        command: Command,
        push: Option<Vec<u8>>,
        prearm: Function,
        _measure: Option<Function>,
        _waited_ms: Option<f64>,
    ) -> Result<(bool, Value), ApiError> {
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
            #[cfg(feature = "worker-checks")]
            Command::CheckDatabase { closed } => {
                db.read(|tx| lifecycle::gate(tx, &key, closed)).map_err(|_| unavailable())?;
                authorized(crate::database_size(&_measure.ok_or_else(unavailable)?)?)
            }
            Command::Probe => {
                let found = db.read(|tx| lifecycle::probe(tx, &key))?;
                Ok((found, Value::Bool(found)))
            }
            Command::Initialize { owner, name } => {
                let push: [u8; 32] = push.and_then(|bytes| bytes.try_into().ok()).ok_or_else(unavailable)?;
                db.write(|tx, out| lifecycle::initialize(tx, out, &key, &owner, &name, now, &push), |_| {})?;
                authorized(Value::Null)
            }
            Command::Advance { closed } => authorized(db.write(
                |tx, _| {
                    lifecycle::advance(tx, &key, closed)?;
                    closed.then(|| lifecycle::projection(tx)).transpose()
                },
                |_| {},
            )?),
            Command::Reconcile { closed, names } => authorized(db.write(
                |tx, out| {
                    lifecycle::gate(tx, &key, closed)?;
                    membership::settle(tx, out, &names.into(), None)?;
                    lifecycle::projection(tx)
                },
                |_| {},
            )?),
            Command::Mine(uid) => {
                let mine = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    membership::mine(tx, &uid, key.id, key.address)
                })?;
                Ok((mine.is_some(), json(mine)?))
            }
            Command::Invite { hash, uid } => authorized(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::show_invite(tx, &hash, now, uid.as_ref())
            })?),
            Command::Join { hash, person, names } => authorized(db.write(
                |tx, out| {
                    lifecycle::gate(tx, &key, false)?;
                    membership::bring_in(tx, out, &hash, &person, &names.into(), now)?;
                    let joined =
                        membership::mine(tx, &person.uid, key.id, key.address)?.ok_or_else(identity::no_workspace)?;
                    Ok((joined, lifecycle::projection(tx)?))
                },
                |_| {},
            )?),
            Command::Call { principal, site, op, content_type, body, oversized } => {
                let row = row::find(&op).ok_or_else(|| row::no_operation(&op))?;
                if row.scope != Scope::Workspace {
                    return Err(row::elsewhere(&row));
                }
                let identify = |at| {
                    db.read(|tx| {
                        lifecycle::gate(tx, &key, false)?;
                        match principal {
                            Principal::Session { uid, id, used_at } => {
                                let (user, role) =
                                    store::user_of_account(tx, &uid)?.ok_or_else(identity::no_workspace)?;
                                lifecycle::session_active(used_at, at)?;
                                Ok(Caller::new(user, key.id, role, identity::Key::Session(id), May::Manage, used_at))
                            }
                            Principal::Bearer(hash) => {
                                let page = format!("{site}/{}/settings/tokens", key.address);
                                Ok(store::token_caller(tx, key.id, Some(&page), &hash, at)?
                                    .ok_or_else(identity::sign_in_first)?)
                            }
                        }
                    })
                };
                let caller = identify(now)?;
                // Only an authenticated caller may cause an alarm write. The serialized turn spans
                // this await, but the lookup transaction does not. A credential can still expire.
                let (caller, now) = if caller.token().is_some()
                    || row.limit != Limit::Others
                    || row.on_top.is_some()
                    || row.noting().is_some()
                {
                    let armed = prearm
                        .call0(&JsValue::UNDEFINED)
                        .and_then(JsCast::dyn_into::<Promise>)
                        .map_err(|_| unavailable())?;
                    JsFuture::from(armed).await.map_err(|_| unavailable())?;
                    let now = Clock.now();
                    let current = identify(now)?;
                    if current.key != caller.key
                        || current.id != caller.id
                        || current.person != caller.person
                        || current.is_bot != caller.is_bot
                    {
                        return Err(identity::sign_in_first());
                    }
                    // Management expiry leaves a working write token. Never gain rights if the
                    // clock moves back. Keep the matching effective role as well as the grant.
                    (if current.may <= caller.may { current } else { caller }, now)
                } else {
                    (caller, now)
                };
                let asks = Asks { account: None, caller: Some(caller) };
                // Workspace owns user and token buckets. Server counted ordinary sessions.
                db.charge(&asks, row.limit, now)?;
                access::admit(&asks, row.who)?;
                let input = operation_input(content_type.as_deref(), body.as_deref(), oversized);
                access::key_opens(&asks, &row, input.as_ref().ok())?;
                let fields = Value::Object(input::fields(&row, input?)?);
                let caller = asks.caller()?;
                // The inner result distinguishes a handler failure from refusal before admission.
                let answer = (|| match row.id {
                    "workspace.list_actions" => {
                        let page = ActionPage::of(input::read(fields)?)?;
                        json(db.read(|tx| page.workspace(tx, caller, now))?)
                    }
                    "channel.show" => {
                        let chat: OneChat = input::read(fields)?;
                        json(db.read(|tx| membership::show_channel(tx, &chat.channel, caller.id))?)
                    }
                    _ => Err(unavailable()),
                })();
                let before = Time(now.0 - identity::HOUR);
                let _not_noted = caller.token().is_some_and(|id| {
                    caller.used_at.is_none_or(|at| at.0 <= before.0)
                        && db.write(|tx, _| store::use_token(tx, id, now, before), |_| {}).is_err()
                });
                // Admission succeeded even if the handler could not find a channel.
                // Only the private object handoff carries the user and measured admission wait.
                #[cfg(feature = "worker-checks")]
                let answer = (caller.id, answer, _waited_ms.map(|n| n as i64), _not_noted);
                authorized(answer)
            }
            Command::VerifyPurge | Command::Forget => {
                db.write(|tx, _| lifecycle::seal(tx, &key), |_| {})?;
                authorized(Value::Null)
            }
        }
    }
}
