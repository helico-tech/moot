//! The Server keeps the provider credentials, attempt and verified answer. Only finish may write.
use std::{collections::HashMap, io, pin::Pin};

use js_sys::{
    Array, Function, Promise, Uint8Array,
    futures::{JsFuture, future_to_promise},
};
use moot_api::{Done, Time};
use moot_server::{
    Clock, credentials,
    identity::{self, Asks, ProviderIdentity, SignedIn},
    oidc::{self, Aim, AsyncHttpClient, Browser, Error, HttpRequest, HttpResponse, Protocol, Why},
    passkeys::{self, ConnectionGeneration, Site, What, Whose},
    questions::{Question, State},
    secrets,
    session::{self, Opening},
    settings::{InvalidBinding, Login},
    store::{self, Kind, lifecycle},
};
use wasm_bindgen::prelude::*;

use super::{Request, Server, json, login::same_session};
use crate::Database;

pub(crate) struct Provider {
    pub(super) name: String,
    pub(super) protocol: Protocol<Http>,
}

/// The only headers the protocol sends are Accept, Content-Type and client authentication.
/// Do not forward the browser's request, or return an exception that could contain credentials.
pub(super) struct Http(Function);

impl<'a> AsyncHttpClient<'a> for Http {
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, io::Error>> + 'a>>;

    fn call(&'a self, request: HttpRequest) -> Self::Future {
        Box::pin(async move {
            let bad = io::ErrorKind::Other;
            let headers = Array::new();
            for (name, value) in request.headers() {
                headers.push(&Array::of2(&name.as_str().into(), &value.to_str().map_err(|_| bad)?.into()));
            }
            let result = self
                .0
                .call4(
                    &JsValue::UNDEFINED,
                    &request.method().as_str().into(),
                    &request.uri().to_string().into(),
                    &headers,
                    &Uint8Array::from(request.body().as_slice()),
                )
                .and_then(JsCast::dyn_into::<Promise>)
                .map_err(|_| bad)?;
            let reply = JsFuture::from(result).await.and_then(JsCast::dyn_into::<Array>).map_err(|_| bad)?;
            let status = reply.get(0).as_f64().ok_or(bad)? as u16;
            let bytes = reply.get(2).dyn_into::<Uint8Array>().map_err(|_| bad)?;
            let mut answer = HttpResponse::new(bytes.to_vec());
            *answer.status_mut() = status.try_into().map_err(|_| bad)?;
            if let Some(content_type) = reply.get(1).as_string() {
                answer.headers_mut().insert("content-type", content_type.parse().map_err(|_| bad)?);
            }
            Ok(answer)
        })
    }
}

impl Provider {
    pub(crate) fn new(login: Login, http: Option<Function>) -> Result<Self, InvalidBinding> {
        // No production transport yet. A configured provider without the private fixture
        // must refuse startup rather than silently disable an operator's login method.
        let http = http.filter(|_| cfg!(feature = "worker-checks")).ok_or(InvalidBinding)?;
        let protocol = Protocol::new(login.issuer, &login.client_id, login.secret.expose(), Http(http));
        Ok(Self { name: login.name, protocol })
    }
}

#[wasm_bindgen]
impl Database {
    pub fn provider_redirect(&self, message: &str, binding: Function) -> Promise {
        let server = Server::new(self, binding);
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            let server = server.filter(|s| s.db.kind() == Kind::Server).ok_or(JsValue::UNDEFINED)?;
            let Some(provider) = &server.access.provider else { return Ok(JsValue::NULL) };
            let request = request.map_err(|_| JsValue::UNDEFINED)?;
            let site = passkeys::sites(Some(&request.site), None).pop().ok_or(JsValue::UNDEFINED)?;
            let mut page = "/login".to_string();
            let next = provider.visit(&server, &site, request, &mut page).await;
            Ok(ProviderRedirect { server, site, page, next }.into())
        })
    }
}

impl Server {
    fn provider_failure(&self, error: Error) -> Why {
        #[cfg(feature = "worker-checks")]
        if let Error::Unreachable(step, reason, _) | Error::Failed(step, reason) = &error {
            let status = if let Error::Unreachable(_, _, status) = error { status } else { None };
            let _ = self.visit.failure.set(moot_server::log::event::auth::provider_failed {
                step,
                reason,
                status,
                cause: None,
            });
        }
        match error {
            Error::Cancelled => Why::Cancelled,
            Error::Unreachable(..) => Why::Unreachable,
            Error::Attempt(_) | Error::Failed(..) => Why::Failed,
        }
    }
}

impl Provider {
    async fn visit(&self, server: &Server, site: &Site, request: Request, page: &mut String) -> Result<Next, Why> {
        let (db, access) = (&server.db, &server.access);
        let now = Clock.now();
        let account = match request.cookie("__Host-moot_session=") {
            Some(secret) => db.read(|tx| store::session(tx, &secrets::hash(secret), now)).map_err(|_| Why::Failed)?,
            None => None,
        };
        let browser = request.cookie("__Host-moot_oidc=").map(|tie| Browser::new(tie, account.as_ref()));
        let asks = Asks { account, caller: None };
        let mut said: HashMap<String, String> =
            serde_json::from_str(request.body.as_deref().ok_or(Why::Late)?).map_err(|_| Why::Late)?;
        let take = |field: &str| oidc::take(&access.attempts, said.get(field), site, browser, now);
        match request.op.as_str() {
            "/oidc/start" => {
                let Some(What::ToProvider { aim, browser }) = take("attempt") else {
                    return Err(Why::Late);
                };
                *page = aim.page();
                let ready = self.protocol.discover(site, now).await.map_err(|error| server.provider_failure(error))?;
                let whose = request.whose(&asks);
                Ok(Next::Authorize(Box::new(Discovered { ready, aim, browser, whose, me: asks.account })))
            }
            "/oidc/callback" => {
                let Some(What::AtProvider { aim, nonce, verifier, .. }) = take("state") else {
                    return Err(Why::Late);
                };
                *page = aim.page();
                #[cfg(feature = "worker-checks")]
                server.visit.returned.set(true);
                let (who, asked_at) = self
                    .protocol
                    .check(site, &mut said, &nonce, verifier, || Clock.now())
                    .await
                    .map_err(|error| server.provider_failure(error))?;
                #[cfg(feature = "worker-checks")]
                server.visit.verified.set(Some(Clock.now()));
                let agent = request.agent();
                Ok(Next::Verified(Box::new(Verified { aim, asks, agent, who, asked_at })))
            }
            _ => Err(Why::Late),
        }
    }
}

enum Next {
    Authorize(Box<Discovered>),
    Verified(Box<Verified>),
}

struct Discovered {
    ready: oidc::Authorization,
    aim: Aim,
    browser: Browser,
    whose: Whose,
    me: Option<SignedIn>,
}

impl Discovered {
    /// Discovery ran outside the gate. Never queue a new callback for a retired step.
    async fn authorize(self, server: &Server) -> Result<String, Why> {
        let me = self.me.as_ref();
        server.check_question(&self.aim, me, Clock.now()).await?;
        if !self.aim.current() || !server.db.read(|tx| same_session(tx, me, Clock.now())).map_err(|_| Why::Failed)? {
            return Err(Why::Late);
        }
        self.ready
            .authorize(self.aim, self.browser, &server.access.attempts, self.whose, &Clock)
            .map_err(|error| server.provider_failure(error))
    }
}

struct Verified {
    aim: Aim,
    asks: Asks,
    agent: String,
    who: ProviderIdentity,
    asked_at: Option<Time>,
}

impl Server {
    /// Check the same question and state after discovery and after the code exchange.
    async fn check_question(&self, aim: &Aim, me: Option<&SignedIn>, now: Time) -> Result<(), Why> {
        let active = match aim {
            Aim::Connect { question: Some(question), session, .. } => {
                let one = self.live_question(&question.link, me.ok_or(Why::Late)?, now).await?;
                one.op.id == "provider.connect" && matches!(one.state, State::Going(id) if id == *session)
            }
            Aim::Again { question: Some(link), .. } => {
                matches!(self.live_question(link, me.ok_or(Why::Late)?, now).await?.state, State::Open)
            }
            _ => true,
        };
        active.then_some(()).ok_or(Why::Late)
    }

    async fn live_question(&self, link: &[u8; 32], me: &SignedIn, now: Time) -> Result<Question, Why> {
        let one = self.access.questions.by_link(link, &me.uid, now).ok_or(Why::Late)?;
        self.may_still_ask(&one).await.map_err(|_| Why::Late)?;
        if Clock.now().0 >= one.expires_at.0 {
            return Err(Why::Late);
        }
        Ok(one)
    }
}

impl Verified {
    /// Reload the exact session under the Server gate. No await between here and the write.
    fn current(&self, server: &Server, session: i64, now: Time) -> Result<SignedIn, Why> {
        let before = self.asks.account.as_ref().ok_or(Why::Late)?;
        server
            .db
            .read(|tx| store::session(tx, &before.hash, now))
            .map_err(|_| Why::Failed)?
            .filter(|me| me.session_id() == Some(session) && me.id == before.id && me.uid == before.uid)
            .ok_or(Why::Late)
    }

    fn connect(
        &self,
        server: &Server,
        site: &Site,
        session: i64,
        generation: &ConnectionGeneration,
        question: Option<&Question>,
        now: Time,
    ) -> Result<(), Why> {
        let me = self.current(server, session, now)?;
        server.fresh(&me, std::slice::from_ref(site), now).map_err(|_| Why::Late)?;
        server
            .db
            .write(
                |tx, _| {
                    // Another callback must not silently replace the connection that won the race.
                    credentials::not_connected(tx, me.id, &self.who.issuer)?;
                    credentials::connect(tx, &me, &self.who, generation, now)
                },
                |_| {},
            )
            .map_err(|_| Why::Failed)??;
        if let Some(question) = question {
            server.access.questions.finish(question, json(Done {}), now);
        }
        Ok(())
    }

    fn again(&self, server: &Server, site: &Site, session: i64, link: Option<[u8; 32]>, now: Time) -> Result<(), Why> {
        let me = self.current(server, session, now)?;
        let sites = std::slice::from_ref(site);
        let (cookie, opening) = Opening::prepare(&self.asks, self.agent.clone(), now).map_err(|_| Why::Failed)?;
        server
            .write_credentials(
                |tx, out| {
                    let account = store::account_at(tx, &self.who)?;
                    if let Err(why) = oidc::check_again(account, me.id, self.asked_at, now) {
                        return Ok(Err(why));
                    }
                    if session::has_passkey(tx, me.id, sites)? {
                        return Ok(Err(Why::Late));
                    }
                    opening.open_from_provider(tx, out, me.id, sites, self.asked_at)?;
                    Ok(Ok(()))
                },
                |_| None,
            )
            .map_err(|_| Why::Failed)??;
        if let Some(link) = link {
            server.access.questions.change(&link, now, |one| one.proved = Some(session));
        }
        #[cfg(feature = "worker-checks")]
        server.visit.signed_in.set(Some(me.id));
        let _ = server.cookie.set(cookie);
        Ok(())
    }

    async fn finish(self, server: &Server, site: &Site) -> Result<String, Why> {
        server.check_question(&self.aim, self.asks.account.as_ref(), Clock.now()).await?;
        let now = Clock.now();
        match &self.aim {
            Aim::Connect { generation, session, to, question } => {
                self.connect(server, site, *session, generation, question.as_deref(), now)?;
                return Ok(format!("{}{}", site.address(), to));
            }
            Aim::Again { session, to, question } => {
                self.again(server, site, *session, *question, now)?;
                return Ok(format!("{}{}", site.address(), to));
            }
            Aim::SignIn { .. } | Aim::Join { .. } => {}
        }
        let (cookie, opening) = Opening::prepare(&self.asks, self.agent, now).map_err(|_| Why::Failed)?;
        let bound = self.asks.account.as_ref();
        let connected = server
            .write_credentials(
                |tx, out| {
                    if !same_session(tx, bound, now)? {
                        return Ok(Err(Why::Late));
                    }
                    Ok(Ok(opening.open_connected(tx, out, &self.who, std::slice::from_ref(site), self.asked_at)?))
                },
                |_| None,
            )
            .map_err(|_| Why::Failed)??;
        #[cfg(feature = "worker-checks")]
        server.visit.signed_in.set(connected);
        let connected = connected.is_some();
        if connected {
            let _ = server.cookie.set(cookie.clone());
        }
        let to = match self.aim {
            Aim::SignIn { to } if connected => to,
            Aim::SignIn { .. } => return Err(Why::Unknown),
            Aim::Join { workspace, id, invited } => oidc::join(&workspace, connected, self.who, async |uid, way| {
                let key = server
                    .db
                    .read(|tx| lifecycle::route(tx, &workspace))?
                    .filter(|key| key.id == id)
                    .ok_or_else(identity::no_workspace)?;
                let account = server.register(&key, invited, uid, way, (cookie, opening), bound).await?;
                #[cfg(feature = "worker-checks")]
                server.visit.signed_in.set(Some(account.id));
                Ok(account)
            })
            .await
            .map_err(|_| Why::Failed)?,
            _ => return Err(Why::Late),
        };
        Ok(format!("{}{}", site.address(), to))
    }
}

/// A one-shot local continuation, never an RPC value or a browser input.
#[wasm_bindgen]
pub struct ProviderRedirect {
    server: Server,
    site: Site,
    page: String,
    next: Result<Next, Why>,
}

#[wasm_bindgen]
impl ProviderRedirect {
    /// Consume the verified answer without opening a session when repair cannot be armed.
    pub fn failed(self) -> String {
        Why::Failed.back(&format!("{}{}", self.site.address(), self.page))
    }

    pub fn finish(mut self, arm: Function, allowed: Function) -> Promise {
        self.server.arm = Some(arm);
        future_to_promise(async move {
            #[cfg(feature = "worker-checks")]
            let start = matches!(self.next, Ok(Next::Authorize(_)));
            let result = match self.next {
                Ok(Next::Authorize(ready)) => ready.authorize(&self.server).await.and_then(|url| {
                    // Validate the final destination before observing a successful start.
                    if allowed.call1(&JsValue::UNDEFINED, &JsValue::from_str(&url)).is_ok_and(|v| v.is_truthy()) {
                        Ok(url)
                    } else {
                        Err(self.server.provider_failure(Error::Unreachable("discovery", "no_answer_of_one", None)))
                    }
                }),
                Ok(Next::Verified(answer)) => answer.finish(&self.server, &self.site).await,
                Err(why) => Err(why),
            };
            #[cfg(feature = "worker-checks")]
            self.server.visit.finish(&self.server.db, start && result.is_ok(), result.as_ref().err().copied());
            let reply = match result {
                Ok(url) => (url, self.server.cookie.into_inner()),
                Err(why) => (why.back(&format!("{}{}", self.site.address(), self.page)), None),
            };
            serde_json::to_string(&reply).map(JsValue::from).map_err(|_| JsValue::UNDEFINED)
        })
    }
}

#[cfg(feature = "worker-checks")]
#[wasm_bindgen]
impl ProviderRedirect {
    pub fn observe(&mut self, snapshot: super::provider_log::Snapshot) {
        self.server.visit.snapshot = Some(snapshot);
    }
}
