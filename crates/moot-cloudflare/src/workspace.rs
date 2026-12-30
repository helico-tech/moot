//! Private messages from Server. A browser never gets to supply a principal, object id or command.
mod calls;
mod confirm;
mod directory;
pub use confirm::Checked;
pub use directory::{Change, Pending};
use js_sys::Function;
use moot_api::{ApiError, Limit, ListEvents, May, OneChat, Scope, Time};
use moot_server::identity::{self, Asks, Caller};
use moot_server::membership::{self, Person};
use moot_server::store::{
    self, Handles, Kind, Uid,
    lifecycle::{self, Key},
};
use moot_server::{Clock, access, chat, history, input, invitations, row, workspace_tokens::Target};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use crate::Database;
use crate::server::{json, stream, unavailable};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Principal {
    Session { uid: Uid, id: i64, used_at: Option<Time> },
    Bearer([u8; 32]),
}

impl Principal {
    fn identify(&self, tx: &store::Transaction, key: &Key, page: Option<&str>, now: Time) -> store::Result<Asks> {
        lifecycle::gate(tx, key, false)?;
        let caller = match self {
            Self::Session { uid, id, used_at } => {
                let (user, role) = store::user_of_account(tx, uid)?.ok_or_else(identity::no_workspace)?;
                Caller::new(user, key.id, role, identity::Key::Session(*id), May::Manage, *used_at)
            }
            Self::Bearer(hash) => {
                store::token_caller(tx, key.id, page, hash, now)?.ok_or_else(identity::sign_in_first)?
            }
        };
        Ok(Asks { account: None, caller: Some(caller) })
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
    Probe,
    Initialize { owner: Person, name: String },
    Advance { closed: bool },
    Reconcile { closed: bool, names: Names },
    Mine(Uid),
    Listen(Vec<(stream::Reader, Option<i64>)>),
    Invite { hash: [u8; 32], uid: Option<Uid> },
    Join { hash: [u8; 32], person: Person, names: Names },
    Call { principal: Principal, site: String, op: String, content_type: Option<String>, body: String },
    Directory { principal: Principal, pending: Pending, of_an_account: bool },
    Commit { principal: Principal, op: String, checked: Checked },
    TokenWorks(Target),
    SameMember(lifecycle::Membership),
    VerifyPurge,
    Forget,
}

/// Private RPC result, separate from anything an operation can return.
#[derive(Serialize, Deserialize)]
pub enum CallResult {
    Answer(Value),
    Commit(Checked),
    Directory(Pending),
}

/// A private instruction for connected sockets, never part of the HTTP result or event log.
#[derive(Serialize)]
enum Signal {
    Typing { users: Vec<i64>, frame: String },
    Presence { key: Key, user: i64, session: Option<i64>, token: Option<i64>, active: bool },
}

#[wasm_bindgen]
impl Database {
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

    /// A typed reply or a redacted error. Never let a driver exception cross the binding.
    pub fn receive(&self, message: &str, push: Option<Vec<u8>>, counts: &Function) -> Result<js_sys::Array, JsError> {
        let mut signal = None;
        let result = serde_json::from_str(message)
            .map_err(|_| unavailable())
            .and_then(|(key, command)| self.apply(key, command, push, &mut signal, counts));
        let invalid = |_| JsError::new("Invalid workspace response");
        let reply = serde_json::to_string(&result).map_err(invalid)?;
        let signal = signal.as_ref().map(serde_json::to_string).transpose().map_err(invalid)?;
        Ok(js_sys::Array::of2(&reply.into(), &signal.into()))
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

    fn apply(
        &self,
        key: Key,
        command: Command,
        push: Option<Vec<u8>>,
        signal: &mut Option<Signal>,
        counts: &Function,
    ) -> Result<Value, ApiError> {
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
        let calls = calls::Calls { kv: counts, key: &key };
        match command {
            Command::Listen(readers) => json(stream::pages(db, &key, readers, |user, token| {
                calls.record(db, user, token, now);
            })?),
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
            Command::Call { principal, site, op, content_type, body } => {
                let row = row::find(&op).ok_or_else(|| row::no_operation(&op))?;
                if row.scope != Scope::Workspace {
                    return Err(row::elsewhere(&row));
                }
                let page = matches!(principal, Principal::Bearer(_))
                    .then(|| format!("{site}/{}/settings/tokens", key.address));
                let asks = db.read(|tx| principal.identify(tx, &key, page.as_deref(), now))?;
                // Workspace owns user and token buckets. Server counted ordinary sessions.
                db.charge(&asks, row.limit, now)?;
                let caller = asks.caller()?;
                if let Some(token) = caller.token() {
                    calls.record(db, caller.id, token, now);
                }
                access::admit(&asks, row.who)?;
                let input = input::json(content_type.as_deref(), body.as_bytes());
                access::key_opens(&asks, &row, input.as_ref().ok())?;
                let fields = Value::Object(input::fields(&row, input?)?);
                if matches!(row.id, "workspace.update" | "user.create_bot" | "user.deactivate" | "user.reactivate") {
                    let pending = Pending::prepare(self, &asks, &row, fields, now);
                    if pending.is_err() {
                        self.touch_token(caller, now);
                    }
                    return json(pending);
                }
                if row.on_top == Some(Limit::Destroys) {
                    let answer = Checked::prepare(self, &key, &principal, &asks, &row, fields, now);
                    // A self-revoke must compare the same last-used line on both turns.
                    if !matches!(answer, Ok(CallResult::Commit(_))) {
                        self.touch_token(caller, now);
                    }
                    return json(answer);
                }
                let make = |tx: &store::Transaction, _: &mut store::Out| tx.charge_makes(caller, now);
                // The inner result distinguishes a handler failure from refusal before admission.
                let answer = (|| match row.id {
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
                    "message.send" => {
                        let send = history::send(caller.id, input::read(fields)?, now, make)?;
                        let (message, _created) = db.write(send, |_| {})?;
                        json(message)
                    }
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
                        // shortcut: the upload default, until the Worker reads max_upload in M5.9-09.
                        json(db.read(|tx| membership::boot(tx, caller.id, Vec::new(), 50_000_000))?)
                    }
                    "typing.start" => {
                        let chat = input::read(fields)?;
                        let (body, users) = db.read(|tx| chat::typing(tx, caller.id, chat))?;
                        let frame = store::Frame::passing(now, body, None)?.text;
                        *signal = Some(Signal::Typing { users, frame });
                        json(moot_api::Done {})
                    }
                    "presence.set" => {
                        let state: moot_api::SetPresence = input::read(fields)?;
                        db.read(|tx| access::people_only(tx, caller.id))?;
                        let session = match caller.key {
                            identity::Key::Session(id) => Some(id),
                            identity::Key::Token(_) => None,
                        };
                        *signal = Some(Signal::Presence {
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
                    _ => Err(unavailable()),
                })();
                self.touch_token(caller, now);
                json(answer.map(CallResult::Answer))
            }
            Command::Directory { principal, pending, of_an_account } => {
                json(pending.commit(self, &key, principal, of_an_account, now))
            }
            Command::Commit { principal, op, checked } => {
                let row = row::find(&op).ok_or_else(unavailable)?;
                // Keep an explicit refusal distinct from transport loss.
                let target = checked.revoking;
                let result = checked.commit(self, &key, &principal, &row, now);
                if result.is_ok()
                    && let Some(target) = target
                {
                    calls.remove(target);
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
            Command::VerifyPurge | Command::Forget => {
                db.write(|tx, _| lifecycle::seal(tx, &key), |_| {})?;
                Ok(Value::Null)
            }
        }
    }
}
