//! Private messages from Server. A browser never gets to supply a principal, object id or command.
#[cfg(feature = "worker-checks")]
mod incoming;

use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{ApiError, DeleteWebhook, Done, May, OneChat, Scope, Time};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Uid,
    lifecycle::{self, Key},
};
use moot_server::{Clock, access, input, preview, push_protocol, row, webhooks};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::Database;
use crate::server::{json, unavailable};
use crate::webhooks::{arrivals, incarnation};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Principal {
    Session { uid: Uid, id: i64, used_at: Option<Time> },
    Bearer([u8; 32]),
}

impl Principal {
    fn missing(self, tx: &store::Transaction, now: Time) -> store::Result<Value> {
        match self {
            Self::Session { uid, .. } => {
                store::user_of_account(tx, &uid)?;
                Err(identity::no_workspace().into())
            }
            Self::Bearer(hash) => {
                store::token_caller(tx, 0, None, &hash, now)?;
                Err(identity::sign_in_first().into())
            }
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

#[derive(Serialize, Deserialize)]
pub enum Command {
    Push(crate::push::Push),
    #[cfg(feature = "worker-checks")]
    Refresh {
        principal: Principal,
        site: String,
        content_type: Option<String>,
        body: String,
        commit: Option<crate::push::Refresh>,
    },
    #[cfg(feature = "worker-checks")]
    Incoming {
        hash: [u8; 32],
        body: Result<String, ApiError>,
    },
    #[cfg(feature = "worker-checks")]
    Post {
        hash: [u8; 32],
        id: i64,
        body: String,
        looking: Option<Vec<i64>>,
    },
    #[cfg(feature = "worker-checks")]
    McpBearer {
        hash: [u8; 32],
        touch: bool,
    },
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
        body: String,
    },
    VerifyPurge,
    Forget,
}

async fn prearm(arm: &Function) -> Result<(), ApiError> {
    let pending = arm.call0(&JsValue::UNDEFINED).and_then(JsCast::dyn_into::<Promise>).map_err(|_| unavailable())?;
    JsFuture::from(pending).await.map_err(|_| unavailable())?;
    Ok(())
}

#[wasm_bindgen]
impl Database {
    /// A typed reply or a redacted error. Never let a driver exception cross the binding.
    pub fn receive(
        &self,
        message: &str,
        counts: Function,
        webhook_now: i64,
        arm: Function,
        deleted: Function,
    ) -> Promise {
        let db = Self(self.0.clone());
        let request = serde_json::from_str(message);
        future_to_promise(async move {
            let result = match request {
                Ok((key, command)) => db.apply(key, command, &counts, Time(webhook_now), &arm, &deleted).await,
                Err(_) => Err(unavailable()),
            };
            serde_json::to_string(&result).map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
        })
    }
}

impl Database {
    async fn apply(
        &self,
        key: Key,
        command: Command,
        counts: &Function,
        webhook_now: Time,
        arm: &Function,
        deleted: &Function,
    ) -> Result<Value, ApiError> {
        let db = &self.0;
        if db.kind() != Kind::Workspace {
            return Err(unavailable());
        }
        let now = Clock.now();
        if key.id == 0 {
            // Do the same indexed lookup for a missing address, but never accept a result.
            return db
                .read(|tx| match command {
                    #[cfg(feature = "worker-checks")]
                    Command::Refresh { principal, .. } => principal.missing(tx, now),
                    Command::Call { principal, .. } => principal.missing(tx, now),
                    #[cfg(feature = "worker-checks")]
                    Command::Incoming { hash, .. } => {
                        store::webhook_behind(tx, &hash)?;
                        Ok(json(crate::server::incoming::Admission::Missing)?)
                    }
                    #[cfg(feature = "worker-checks")]
                    Command::McpBearer { hash, .. } => {
                        store::token_caller(tx, 0, None, &hash, now)?;
                        Ok(Value::Bool(false))
                    }
                    Command::Invite { hash, .. } => {
                        store::find_invite(tx, &hash, now)?;
                        Err(store::Error::WrongSchema)
                    }
                    _ => Err(store::Error::WrongSchema),
                })
                .map_err(Into::into);
        }
        #[cfg(feature = "worker-checks")]
        let incoming = incoming::Incoming { db: self, key: &key, counts, now: webhook_now };
        match command {
            #[cfg(feature = "worker-checks")]
            Command::Incoming { hash, body } => incoming.admit(hash, body),
            #[cfg(feature = "worker-checks")]
            Command::Post { hash, id, body, looking } => incoming.post(hash, id, body, looking, arm).await,
            #[cfg(feature = "worker-checks")]
            Command::Refresh { principal, site, content_type, body, commit } => {
                let row = row::find("push.keep").ok_or_else(unavailable)?;
                let (asks, fields) = self.admit(&key, principal, &site, &row, content_type.as_deref(), &body)?;
                let Principal::Session { uid, id: session_id, .. } = principal else {
                    return Err(identity::browsers_only());
                };
                let user_id = asks.caller()?.id;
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
                        return json((user_id, off));
                    };
                    crate::push::keep(db, &key, &uid, &new, commit)?;
                    json(Done {})
                })();
                json(answer)
            }
            Command::Push(push) => crate::push::workspace(db, &key, push),
            #[cfg(feature = "worker-checks")]
            Command::McpBearer { hash, touch } => {
                let caller = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    store::token_caller(tx, key.id, None, &hash, now)
                })?;
                if touch && let Some(caller) = &caller {
                    self.touch_token(caller, now);
                }
                Ok(Value::Bool(caller.is_some()))
            }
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
            Command::Mine(uid) => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::mine(tx, &uid, key.id, key.address)
            })?),
            Command::Invite { hash, uid } => json(db.read(|tx| {
                lifecycle::gate(tx, &key, false)?;
                membership::show_invite(tx, &hash, now, uid.as_ref())
            })?),
            Command::Join { hash, person, names } => {
                let joining = db.read(|tx| {
                    lifecycle::gate(tx, &key, false)?;
                    Ok(membership::joining(tx, &hash, &person.uid, now)?.is_some())
                })?;
                if joining {
                    prearm(arm).await?;
                }
                json(db.write(
                    |tx, out| {
                        lifecycle::gate(tx, &key, false)?;
                        membership::bring_in(tx, out, &hash, &person, &names.into(), Clock.now())?;
                        let joined = membership::mine(tx, &person.uid, key.id, key.address)?
                            .ok_or_else(identity::no_workspace)?;
                        Ok((joined, lifecycle::projection(tx)?))
                    },
                    |_| {},
                )?)
            }
            Command::Call { principal, site, op, content_type, body } => {
                let row = row::find(&op).ok_or_else(|| row::no_operation(&op))?;
                if row.scope != Scope::Workspace {
                    return Err(row::elsewhere(&row));
                }
                let (asks, fields) = self.admit(&key, principal, &site, &row, content_type.as_deref(), &body)?;
                let caller = asks.caller()?;
                // Never distinguish a missing workspace by attempting to arm before authentication.
                // The object turn spans the await, but the token and its manage grant can expire.
                let mut now = now;
                if row.id == "webhook.delete" && fields["sure"] == true {
                    prearm(arm).await?;
                    now = Clock.now();
                    if let Some(id) = caller.token()
                        && !db.read(|tx| store::still_has_token(tx, id, now))?
                    {
                        return Err(identity::sign_in_first());
                    }
                    // webhooks::delete checks the current rights in the write at this new time.
                }
                // The inner result distinguishes a handler failure from refusal before admission.
                let answer = (|| match row.id {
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
                    "webhook.delete" => {
                        let input: DeleteWebhook = input::read(fields)?;
                        if !input.sure {
                            let about = db.read(|tx| {
                                let asked = webhooks::ask_delete(tx, caller, input, now)?;
                                let lines = asked.lines.ok_or_else(unavailable)?;
                                Ok(preview::about(Some(store::workspace(tx)?.name), &row, lines, &asked.input))
                            })?;
                            return Err(preview::sure_first(about));
                        }
                        let actor = asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None)?;
                        db.write(|tx, out| webhooks::delete(tx, out, caller, input.webhook_id, actor, now), |_| {})?;
                        // Only the committed deletion can stop an in-flight post, before any replanning.
                        let _ = deleted.call1(&JsValue::UNDEFINED, &input.webhook_id.into());
                        arrivals(counts, incarnation(&key), |hooks| {
                            hooks.remove(&input.webhook_id);
                        });
                        json(Done {})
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

    fn admit(
        &self,
        key: &Key,
        principal: Principal,
        site: &str,
        row: &row::Row,
        content_type: Option<&str>,
        body: &str,
    ) -> Result<(Asks, Value), ApiError> {
        let db = &self.0;
        let now = Clock.now();
        let caller = db.read(|tx| {
            lifecycle::gate(tx, key, false)?;
            match principal {
                Principal::Session { uid, id, used_at } => {
                    let (user, role) = store::user_of_account(tx, &uid)?.ok_or_else(identity::no_workspace)?;
                    Ok(Caller::new(user, key.id, role, identity::Key::Session(id), May::Manage, used_at))
                }
                Principal::Bearer(hash) => {
                    let page = format!("{site}/{}/settings/tokens", key.address);
                    Ok(store::token_caller(tx, key.id, Some(&page), &hash, now)?.ok_or_else(identity::sign_in_first)?)
                }
            }
        })?;
        let asks = Asks { account: None, caller: Some(caller) };
        access::admit(&asks, row.who)?;
        let input = input::json(content_type, body.as_bytes());
        access::key_opens(&asks, row, input.as_ref().ok())?;
        let fields = Value::Object(input::fields(row, input?)?);
        Ok((asks, fields))
    }

    fn touch_token(&self, caller: &Caller, now: Time) {
        if let Some(id) = caller.token() {
            let before = Time(now.0 - identity::HOUR);
            if caller.used_at.is_none_or(|at| at.0 <= before.0) {
                let _ = self.0.write(|tx, _| store::use_token(tx, id, now, before), |_| {});
            }
        }
    }
}
