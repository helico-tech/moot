//! Server owns each socket. Workspace authorizes every page, including a quiet heartbeat.
use super::{Command, Database, Key, Request, Result, Server, unavailable};
use js_sys::{Function, Promise, futures::future_to_promise};
use moot_api::{ApiError, Close, ErrorCode, Event, EventBody, Time};
use moot_server::{
    Clock, VERSION, identity, secrets,
    store::{self, AddressLimit, Kind, Store, Uid, lifecycle},
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

/// Private RPC only. Never put the initial bearer digest in a socket attachment.
#[derive(Serialize, Deserialize)]
pub(crate) enum Reader {
    Member(Uid),
    Bearer([u8; 32]),
    Token { id: i64, user: i64 },
}

// A resumed token may have gone with its owner, or only its grant may have ended.
#[derive(Serialize, Deserialize)]
pub(crate) enum Access {
    Admitted(Page),
    Deactivated,
    SignedOut,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Page {
    user: i64,
    membership: lifecycle::Membership,
    token: Option<i64>,
    seq: i64,
    more: bool,
    reset: bool,
    frames: Vec<String>,
}

/// The bridge materializes SQL results. Read small chunks and bound the whole RPC, not just
/// one socket's page. A single event always makes progress, even if it exceeds the budget.
struct Budget {
    bytes: usize,
    frames: u32,
}

fn replay(
    tx: &store::Transaction,
    user: i64,
    mut cursor: i64,
    budget: &mut Budget,
) -> store::Result<Option<store::Page>> {
    let mut frames = Vec::new();
    loop {
        let count = budget.frames.min(16);
        let Some(part) = store::events_after(tx, user, cursor, count)? else { return Ok(None) };
        cursor = part.seq;
        for (seq, text) in part.frames {
            budget.bytes = budget.bytes.saturating_sub(text.len());
            budget.frames -= 1;
            frames.push((seq, text));
            if budget.bytes == 0 {
                return Ok(Some(store::Page { frames, seq, more: true }));
            }
        }
        if !part.more || budget.frames == 0 {
            return Ok(Some(store::Page { frames, seq: cursor, more: part.more }));
        }
    }
}

pub(crate) fn pages(
    db: &Store,
    key: &Key,
    requests: Vec<(Reader, Option<i64>)>,
    used: impl Fn(i64, i64),
) -> Result<Vec<Access>> {
    let mut budget = Budget { bytes: 1024 * 1024, frames: 500 };
    let mut pages = Vec::new();
    for (reader, after) in requests {
        let opening = matches!(reader, Reader::Bearer(_));
        let page = page(db, key, reader, after, &mut budget)?;
        if opening && let Access::Admitted(Page { user, token: Some(token), .. }) = &page {
            used(*user, *token);
        }
        pages.push(page);
        if budget.bytes == 0 || budget.frames == 0 {
            break;
        }
    }
    Ok(pages)
}

fn page(db: &Store, key: &Key, reader: Reader, after: Option<i64>, budget: &mut Budget) -> Result<Access> {
    let now = Clock.now();
    let before = Time(now.0 - identity::HOUR);
    let mut touch = None;
    let page = db.read(|tx| {
        if key.id != 0 {
            lifecycle::gate(tx, key, false)?;
        }
        let (user, token) = match reader {
            Reader::Member(uid) => {
                let Some((id, _)) = store::user_of_account(tx, &uid)? else { return Ok(Access::Deactivated) };
                (id, None)
            }
            Reader::Bearer(hash) => {
                let Some(caller) = store::token_caller(tx, key.id, None, &hash, now)? else {
                    return Ok(Access::SignedOut);
                };
                if caller.used_at.is_none_or(|at| at.0 <= before.0) {
                    touch = caller.token();
                }
                (caller.id, caller.token())
            }
            Reader::Token { id, user } => {
                let Some(used) = store::listening(tx, id, user, now)? else {
                    return Ok(if store::is_deactivated(tx, user)? { Access::Deactivated } else { Access::SignedOut });
                };
                if after.is_some() && used.is_none_or(|at| at.0 <= before.0) {
                    touch = Some(id);
                }
                (user, Some(id))
            }
        };
        if key.id == 0 {
            return Ok(Access::Deactivated);
        }
        let membership = lifecycle::active_membership(tx, user)?;
        let found = match after {
            Some(seq) => replay(tx, user, seq, budget)?,
            None => None,
        };
        let reset = after.is_some() && found.is_none();
        let store::Page { seq, frames, more } = match found {
            Some(page) => page,
            None => store::Page { seq: store::newest_seq(tx)?, frames: Vec::new(), more: false },
        };
        Ok(Access::Admitted(Page {
            user,
            membership,
            token,
            seq,
            more,
            reset,
            frames: frames.into_iter().map(|(_, text)| text).collect(),
        }))
    })?;
    if matches!(page, Access::Admitted(_))
        && let Some(id) = touch
    {
        let _ = db.write(|tx, _| store::use_token(tx, id, now, before), |_| {});
    }
    Ok(page)
}

/// All fields come from private bindings. No cookie, token or reusable database lookup key.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Subscription {
    key: Key,
    membership: lifecycle::Membership,
    user: i64,
    login: Login,
    seq: i64,
    // A blocked socket must still notice revocation. Never read or advance history for that check.
    #[serde(default, skip_serializing)]
    check: bool,
}

#[derive(Deserialize, Serialize)]
enum Login {
    Session { id: i64, marker: [u8; 32] },
    Token(i64),
}

#[derive(Default, Serialize)]
struct Batch {
    close: Option<(u16, &'static str)>,
    superseded: bool,
    next: Option<Subscription>,
    frames: Vec<String>,
    more: bool,
}

fn end(why: Close) -> Batch {
    Batch { close: Some((why.code, why.reason)), ..Batch::default() }
}

fn event(seq: Option<i64>, body: EventBody) -> Result<String> {
    serde_json::to_string(&Event { seq, at: Clock.now(), body }).map_err(|_| unavailable())
}

impl Server {
    async fn listen(&self, request: Request, since: Vec<String>) -> Result<Batch> {
        self.transport_keys("/{workspace}/api/v1/events", request.how(), None);
        let address = request.workspace.as_deref().ok_or_else(unavailable)?.to_lowercase();
        let (reader, login) = if let Some(bearer) = request.bearer() {
            (Reader::Bearer(secrets::hash(bearer)), None)
        } else {
            // Preserve the entry's strict cookie rule. A bearer wins even with a cookie.
            if request.cookie.as_deref().is_some_and(|s| !s.is_empty())
                && (request.origin.as_ref() != Some(&request.site)
                    || request.fetch_site.as_deref().is_some_and(|s| s != "same-origin"))
            {
                // A failed bucket write must not turn a forbidden origin into a socket.
                if let Err(error) = self.charge_address(AddressLimit::WrongSite, request.address(), Clock.now())
                    && error.code == ErrorCode::RateLimited
                {
                    return Err(error);
                }
                return Err(ApiError::new(ErrorCode::Forbidden, "This request came from another site."));
            }
            let Some(me) = Self::identify(&self.db, &request, Clock.now())?.account else {
                if request.session()?.is_some() {
                    self.charge_address(AddressLimit::WrongSession, request.address(), Clock.now())?;
                }
                return Ok(end(Close::SIGNED_OUT));
            };
            let login = Login::Session { id: me.session()?.id, marker: secrets::rotation(&me.hash) };
            (Reader::Member(me.uid), Some(login))
        };
        let key = self.db.read(|tx| lifecycle::route(tx, &address))?.unwrap_or_else(Key::nowhere);
        let cursor = match since.as_slice() {
            [] => Some(None),
            [s] => s.parse::<i64>().ok().map(Some),
            _ => None,
        };
        // Identify the member before reserving a slot. Over-limit upgrades never read history.
        let read = Command::Listen(vec![(reader, None)]);
        let access = self.call::<Vec<Access>>(&key, read).await?.pop().ok_or_else(unavailable)?;
        let Access::Admitted(mut page) = access else {
            if login.is_none() && matches!(access, Access::SignedOut) {
                self.charge_address(AddressLimit::WrongToken, request.address(), Clock.now())?;
            }
            return Ok(end(if login.is_some() { Close::DEACTIVATED } else { Close::SIGNED_OUT }));
        };
        let Some(cursor) = cursor else { return Ok(end(Close::BAD_SINCE)) };
        if let Some(seq) = cursor {
            // Negative or future positions are always outside the log. Never round them in JS.
            page.seq = if (0..=page.seq).contains(&seq) { seq } else { -1 };
            page.more = true;
        }
        let login = login.or_else(|| page.token.map(Login::Token)).ok_or_else(unavailable)?;
        batch(key, login, page)
    }

    async fn resume(&self, subs: Vec<Subscription>) -> Result<Vec<Option<Batch>>> {
        let now = Clock.now();
        let key = subs.first().ok_or_else(unavailable)?.key.clone();
        let mut results: Vec<_> = (0..subs.len()).map(|_| None).collect();
        let mut requests = Vec::new();
        let mut waiting = Vec::new();
        self.db.read(|tx| {
            let current = lifecycle::route(tx, &key.address)?;
            for (index, sub) in subs.into_iter().enumerate() {
                if current.as_ref() != Some(&sub.key) || key != sub.key {
                    results[index] = Some(end(Close::DEACTIVATED));
                    continue;
                }
                let reader = match sub.login {
                    Login::Session { id, marker } => {
                        let Some(hash) = store::session_hash(tx, id, now)? else {
                            results[index] = Some(end(Close::SIGNED_OUT));
                            continue;
                        };
                        if secrets::rotation(&hash) != marker {
                            results[index] = Some(end(Close::NEW_COOKIE));
                            continue;
                        }
                        let me = store::session(tx, &hash, now)?.ok_or(store::Error::Storage)?;
                        Reader::Member(me.uid)
                    }
                    Login::Token(id) => Reader::Token { id, user: sub.user },
                };
                requests.push((reader, (!sub.check).then_some(sub.seq)));
                waiting.push((index, sub));
            }
            Ok(())
        })?;
        if !requests.is_empty() {
            let pages = self.call::<Vec<Access>>(&key, Command::Listen(requests)).await?;
            // Unanswered readers keep their place. Only an explicit refusal ends access.
            for ((index, sub), page) in waiting.into_iter().zip(pages) {
                results[index] = Some(match page {
                    Access::Admitted(page) if page.membership == sub.membership && page.user == sub.user => {
                        if sub.check {
                            Batch { next: Some(sub), ..Batch::default() }
                        } else {
                            batch(sub.key, sub.login, page)?
                        }
                    }
                    // A later membership can have its own, newer presence declaration.
                    Access::Admitted(_) => Batch { superseded: true, ..end(Close::DEACTIVATED) },
                    Access::SignedOut => end(Close::SIGNED_OUT),
                    Access::Deactivated => end(Close::DEACTIVATED),
                });
            }
        }
        Ok(results)
    }
}

fn batch(key: Key, login: Login, page: Page) -> Result<Batch> {
    if page.reset {
        return Ok(Batch { frames: vec![event(None, EventBody::Reset {})?], ..end(Close::RESET) });
    }
    let next = Subscription { key, membership: page.membership, user: page.user, login, seq: page.seq, check: false };
    Ok(Batch { frames: page.frames, next: Some(next), more: page.more, ..Batch::default() })
}

#[wasm_bindgen]
impl Database {
    /// A fresh upgrade or a version-checked hibernation attachment, never a message from a socket.
    pub fn stream(&self, binding: Function, input: &str, query: Option<String>) -> Promise {
        let server = Server::new(self, binding);
        let input = input.to_owned();
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            let opening = query.is_some();
            let batch = async {
                if server.db.kind() != Kind::Server {
                    return Err(unavailable());
                }
                match query {
                    Some(since) => {
                        let first = server
                            .listen(
                                serde_json::from_str(&input).map_err(|_| unavailable())?,
                                serde_json::from_str(&since).map_err(|_| unavailable())?,
                            )
                            .await?;
                        Ok(vec![Some(first)])
                    }
                    None => server.resume(serde_json::from_str(&input).map_err(|_| unavailable())?).await,
                }
            }
            .await;
            match batch {
                Ok(pages) => serde_json::to_string(&pages),
                Err(error) if opening && matches!(error.code, ErrorCode::Forbidden | ErrorCode::RateLimited) => {
                    serde_json::to_string(&serde_json::json!({"status": error.code.status(), "error": error}))
                }
                Err(_) => return Err(JsValue::UNDEFINED),
            }
            .map(JsValue::from)
            .map_err(|_| JsValue::UNDEFINED)
        })
    }

    pub fn here(&self, sessions: &str) -> std::result::Result<String, JsError> {
        let sessions: Vec<i64> = serde_json::from_str(sessions).map_err(|_| JsError::new("Invalid sessions"))?;
        let found = self
            .0
            .read(|tx| store::present_sessions(tx, &sessions, Clock.now()))
            .map_err(|_| JsError::new("Session unavailable"))?;
        serde_json::to_string(&found).map_err(|_| JsError::new("Invalid sessions"))
    }

    /// Keep a fixed-size marker in the socket even for a long list of active users.
    pub fn presence(&self, users: &str) -> std::result::Result<js_sys::Array, JsError> {
        let active_user_ids = serde_json::from_str(users).map_err(|_| JsError::new("Invalid presence"))?;
        let frame =
            event(None, EventBody::Presence { active_user_ids }).map_err(|_| JsError::new("Invalid presence"))?;
        let tag = js_sys::Uint8Array::from(secrets::hash(users).as_slice());
        Ok(js_sys::Array::of2(&tag, &frame.into()))
    }

    pub fn reset(&self) -> std::result::Result<String, JsError> {
        event(None, EventBody::Reset {}).map_err(|_| JsError::new("Invalid reset"))
    }

    pub fn ping(&self, seq: i64) -> std::result::Result<String, JsError> {
        event(Some(seq), EventBody::Ping { version: VERSION.into() }).map_err(|_| JsError::new("Invalid ping"))
    }
}
