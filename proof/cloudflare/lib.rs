//! Local M5.9-01 adapter. The selected server code is copied into target/ by sources.mjs.
#![allow(dead_code)] // Only a slice of the native types and helpers is exercised.
use std::rc::Rc;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use auth::{Asks, Caller, SignedIn};
use http::{HeaderMap, HeaderName, HeaderValue, header};
use moot_api::{Account, ApiError, ChannelKind, ErrorCode, May, Nothing, Role, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use store::{Out, Transaction};
use wasm_bindgen::prelude::*;

mod store;
use moot_server::{Clock, attachments, input, mentions, text};

#[wasm_bindgen(start)]
pub fn diagnostics() {
    std::panic::set_hook(Box::new(|info| {
        if info.payload_as_str().is_some_and(|s| s.contains("time not implemented")) {
            wasm_bindgen::throw_str("Wasm target has no system clock");
        }
    }));
}

type Uid = [u8; 16];

mod ops {
    use super::*;
    pub fn invalid(message: impl Into<String>) -> ApiError {
        ApiError::new(ErrorCode::Invalid, message)
    }
}

mod passkeys {
    use super::{ApiError, Cx, ErrorCode, Time, Uid, auth, event, ops::invalid, store};
    use std::collections::{HashMap, VecDeque};
    use std::net::IpAddr;
    use std::sync::{Mutex, PoisonError};
    include!("passkeys.rs");

    fn broken(_: WebauthnError) -> store::Error {
        store::Error::Other("webauthn-rs cannot start".into())
    }

    fn failed(reason: &'static str) {
        event::auth::not_signed_in { with: "passkey", reason }.log();
    }

    fn refused(reason: &'static str) -> ApiError {
        match reason {
            "another_challenge" | "another_address" => invalid(reason),
            _ => did_not_work(),
        }
    }
}

mod auth {
    use super::*;
    pub use moot_server::secrets::{hash, secret, uid};
    use passkeys::{New, Site};
    use serde_json::Map;
    use std::convert::Infallible as Identity;
    use store::NewAccount;
    use webauthn_rs::prelude::{AuthenticationResult, DiscoverableAuthentication, Passkey};
    include!("identity.rs");

    pub async fn to_the_end<T>(work: impl Future<Output = Result<T, ApiError>>) -> Result<T, ApiError> {
        work.await
    }
}

mod setup {
    use super::*;
    use auth::{Opening, Way, add_person};
    use moot_api::{FinishPasskey, Start, StartSetup};
    use moot_server::session::Wanted;
    use passkeys::{New, Person, What, Whose};
    include!("setup.rs");
}
mod login {
    use super::*;
    use auth::{self as session, Opening};
    use moot_api::{Done, Finish, Start};
    use passkeys::{Site, What, Whose};
    use serde_json::Map;
    use webauthn_rs::prelude::DiscoverableAuthentication;
    include!("login.rs");
}
mod message {
    use super::*;
    use moot_api::{EventBody, Message, OneMessage, SendMessage};
    use store::{Door, Sent};
    include!("message.rs");
}
mod replay {
    include!("event.rs");
}
mod chat {
    use super::*;
    pub fn direct(
        _: &Transaction,
        _: &mut Out,
        _: &[moot_api::UserRef],
        _: i64,
        _: Time,
    ) -> store::Result<(i64, bool)> {
        Err(ops::invalid("Only existing channels in this proof").into())
    }
}

// There is no native log, push service or presence in the proof.
mod event {
    #[allow(non_camel_case_types)]
    pub mod auth {
        pub struct signed_in {
            pub account: i64,
            pub with: &'static str,
        }
        pub struct not_signed_in {
            pub reason: &'static str,
            pub with: &'static str,
        }
        impl signed_in {
            pub fn log(self) {}
        }
        impl not_signed_in {
            pub fn log(self) {}
        }
    }
}
mod push {
    pub async fn end_old(_: &super::Server) {}
    pub fn tell(_: &super::App, _: i64) {}
}

#[derive(Clone)]
struct App {
    store: Transaction,
    clock: Clock,
}
impl App {
    fn maker(&self, _: i64) -> impl FnOnce(&Transaction, &mut Out) -> store::Result<()> + use<> {
        |_, _| Err(ops::invalid("Only existing channels in this proof").into())
    }
    fn wrote(&self, _: &Caller) {}
}
struct Server {
    url: Option<String>,
    accounts: Transaction,
    attempts: Rc<passkeys::Attempts>,
    clock: Clock,
}
type Shared = Server;

struct Browser {
    user_agent: String,
    name: String,
    sent: OnceLock<HeaderMap>,
}
mod cookies {
    use super::*;
    use auth::hash;
    include!("cookies.rs");

    pub fn session_name(server: &Shared, headers: &HeaderMap) -> String {
        cookie_name(COOKIE, is_https(server, headers), headers)
    }
}
struct Address {
    ip: std::net::IpAddr,
}
struct Cx {
    asks: Asks,
    browser: Browser,
    address: Address,
    site: passkeys::Site,
}
include!("context.rs");
impl Cx {
    fn site(&self, _: &Server) -> Result<&passkeys::Site, ApiError> {
        Ok(&self.site)
    }
}

#[derive(Serialize, Deserialize)]
struct SetupDone {
    account: Account,
    uid: Uid,
    workspace_name: String,
    address: String,
}

// Only the internal Server -> Workspace RPC carries this. No session secret or hash crosses that boundary.
#[derive(Serialize, Deserialize)]
struct Member {
    uid: Uid,
    session: i64,
    used_at: Option<Time>,
}

#[wasm_bindgen]
pub struct Proof {
    site: passkeys::Site,
    attempts: Rc<passkeys::Attempts>,
}

// The chosen operations only await local reads/writes. Never suspend inside transactionSync.
fn finish(work: impl Future<Output = Result<Value, ApiError>>) -> Result<String, JsError> {
    match std::pin::pin!(work).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(value)) => Ok(serde_json::to_string(&value)?),
        Poll::Ready(Err(e)) => Err(JsError::new(&format!("{:?}: {}", e.code, e.message))),
        Poll::Pending => Err(JsError::new("Transaction tried to suspend")),
    }
}

fn decode<T: serde::de::DeserializeOwned>(input: &str) -> Result<T, ApiError> {
    serde_json::from_str(input).map_err(|_| ops::invalid("Bad proof input"))
}

#[wasm_bindgen]
impl Proof {
    #[wasm_bindgen(constructor)]
    pub fn new(origin: &str) -> Result<Proof, JsError> {
        let site = passkeys::sites(Some(origin), None).pop().ok_or_else(|| JsError::new("Invalid test origin"))?;
        Ok(Self { site, attempts: Rc::default() })
    }

    pub fn server(
        &self,
        sql: js_sys::Function,
        op: &str,
        input: &str,
        cookie: Option<String>,
    ) -> Result<String, JsError> {
        finish(async {
            let server = &Server {
                url: Some(self.site.address()),
                accounts: Transaction(sql),
                attempts: self.attempts.clone(),
                clock: Clock,
            };
            let mut headers = HeaderMap::new();
            // The test transport only accepts the configured HTTPS origin. Forward its authority, including any port.
            let url = self.site.address();
            let host = url.strip_prefix("https://").ok_or_else(|| ops::invalid("HTTPS required"))?;
            headers.insert(header::HOST, HeaderValue::from_str(host).map_err(|_| ops::invalid("Invalid host"))?);
            if let Some(cookie) = cookie {
                let value = HeaderValue::from_str(&cookie).map_err(|_| ops::invalid("Invalid cookie header"))?;
                headers.insert(header::COOKIE, value);
            }
            let mut cx = self.context();
            cx.browser.name = cookies::session_name(server, &headers);
            cx.asks.account = cookies::signed_in(server, &headers).await?;
            let data = match op {
                "seed" => {
                    if store::has_accounts(&server.accounts)? {
                        return Err(ops::invalid("Already registered"));
                    }
                    let secret = auth::secret()?;
                    store::add_setup_link(&server.accounts, &auth::hash(&secret), Clock.now())?;
                    json!(secret)
                }
                "setup.start" => json!(setup::start(server, &cx, decode(input)?).await?),
                "setup.finish" => json!(setup::finish(server, &cx, decode(input)?).await?),
                "auth.start" => json!(login::start(server, &cx, Nothing {}).await?),
                "auth.finish" => json!(login::finish(server, &cx, decode(input)?).await?),
                "auth.logout" => json!(login::logout(server, &cx, Nothing {}).await?),
                "member" => {
                    let me = cx.account()?;
                    json!(Member { uid: me.uid, session: me.session()?.id, used_at: me.used_at })
                }
                _ => return Err(ops::invalid("Not in Server")),
            };
            let sent = cx.browser.sent.into_inner().unwrap_or_default();
            let mut headers = serde_json::Map::new();
            for (name, value) in &sent {
                headers.insert(name.to_string(), json!(value.to_str().map_err(|_| ops::invalid("Invalid header"))?));
            }
            Ok(json!({ "data": data, "headers": headers }))
        })
    }

    pub fn workspace(&self, sql: js_sys::Function, op: &str, input: &str, member: &str) -> Result<String, JsError> {
        finish(async {
            let app = &App { store: Transaction(sql), clock: Clock };
            let tx = &app.store;
            if op == "create" {
                // One workspace. Seed its channels only after Server has committed the real owner's account.
                let SetupDone { account, uid, address, workspace_name } = decode(input)?;
                let now = Clock.now();
                store::set_place(tx, 1, &address)?;
                let owner = store::NewUser {
                    account: Some(uid),
                    handle: &account.handle,
                    name: &account.name,
                    role: Role::Owner,
                };
                let id = store::add_user(tx, &owner, now)?;
                let general = store::add_channel(tx, ChannelKind::Public, "general", "", id, now)?;
                store::name_workspace(tx, &workspace_name, general, now)?;
                store::add_member(tx, general, id, now)?;
                store::add_channel(tx, ChannelKind::Public, "outside", "", id, now)?;
                let private = store::add_channel(tx, ChannelKind::Private, "private", "", id, now)?;
                store::add_member(tx, private, id, now)?;
                return Ok(json!(store::workspace(tx)?));
            }
            let Member { uid, session, used_at } = decode(member)?;
            let (id, role) = store::user_of_account(tx, &uid)?.ok_or_else(auth::no_workspace)?;
            let mut cx = self.context();
            cx.asks.caller = Some(Caller::new(id, 1, role, auth::Key::Session(session), May::Manage, used_at));
            let row = moot_server::row::find(op).ok_or_else(|| moot_server::row::no_operation(op))?;
            let body = input::json(Some("application/json"), input.as_bytes())?;
            let fields = Value::Object(input::fields(&row, body)?);
            match op {
                "message.send" => Ok(json!(message::send(app, &cx, input::read(fields)?).await?)),
                "message.show" => Ok(json!(message::show(app, &cx, input::read(fields)?).await?)),
                "event.list" => Ok(json!(replay::list(app, &cx, input::read(fields)?).await?)),
                _ => Err(ops::invalid("Not in Workspace")),
            }
        })
    }
}

impl Proof {
    fn context(&self) -> Cx {
        Cx {
            asks: Asks::default(),
            browser: Browser { user_agent: "Chromium proof".into(), name: String::new(), sent: OnceLock::new() },
            site: self.site.clone(),
            address: Address { ip: std::net::Ipv4Addr::LOCALHOST.into() },
        }
    }
}
