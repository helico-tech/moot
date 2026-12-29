//! The Server keeps the provider credentials, attempt and verified answer. Only finish may write.
use std::{collections::HashMap, io, pin::Pin, rc::Rc};

use js_sys::{
    Array, Function, Promise, Uint8Array,
    futures::{JsFuture, future_to_promise},
};
use moot_api::Time;
use moot_server::{
    Clock,
    identity::{Asks, ProviderIdentity},
    oidc::{self, Aim, AsyncHttpClient, Browser, Error, HttpRequest, HttpResponse, Protocol, Why},
    passkeys::{self, Site, What},
    secrets,
    session::Opening,
    store::{self, Kind, Store},
};
use wasm_bindgen::prelude::*;

use super::Request;
use crate::{Access, Database};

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

#[wasm_bindgen]
impl Database {
    /// A private constructor binding. Only the local fixture supplies these settings at this checkpoint.
    pub fn configure_provider(
        &mut self,
        issuer: &str,
        id: &str,
        secret: &str,
        name: &str,
        http: Function,
    ) -> Result<(), JsError> {
        let invalid = || JsError::new("Invalid login provider settings.");
        let access = self.1.as_mut().and_then(Rc::get_mut).ok_or_else(invalid)?;
        let issuer = oidc::issuer(issuer).map_err(|_| invalid())?;
        let url = issuer.url();
        if self.0.kind() != Kind::Server
            || access.provider.is_some()
            || url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || [id, secret].iter().any(|s| s.trim().is_empty() || s.contains(char::is_control))
        {
            return Err(invalid());
        }
        let name = oidc::name(name).map_err(|_| invalid())?;
        access.provider = Some(Provider { name, protocol: Protocol::new(issuer, id, secret, Http(http)) });
        Ok(())
    }

    pub fn provider_redirect(&self, message: &str) -> Promise {
        let (db, access) = (self.0.clone(), self.1.clone());
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            let Some(access) = access.filter(|_| db.kind() == Kind::Server) else { return Err(JsValue::UNDEFINED) };
            let Some(provider) = &access.provider else { return Ok(JsValue::NULL) };
            let request = request.map_err(|_| JsValue::UNDEFINED)?;
            let site = passkeys::sites(Some(&request.site), None).pop().ok_or(JsValue::UNDEFINED)?;
            let next = provider.visit(&db, &access, &site, request).await;
            Ok(ProviderRedirect { db, site, next }.into())
        })
    }
}

fn failure(error: Error) -> Why {
    match error {
        Error::Cancelled => Why::Cancelled,
        Error::Unreachable(..) => Why::Unreachable,
        Error::Attempt(_) | Error::Failed(..) => Why::Failed,
    }
}

impl Provider {
    async fn visit(&self, db: &Store, access: &Access, site: &Site, request: Request) -> Result<Next, Why> {
        let now = Clock.now();
        let account = match request.cookie("__Host-moot_session=") {
            Some(secret) => db.read(|tx| store::session(tx, &secrets::hash(secret), now)).map_err(|_| Why::Failed)?,
            None => None,
        };
        let browser = request.cookie("__Host-moot_oidc=").map(|tie| Browser::new(tie, account.as_ref()));
        let asks = Asks { account, caller: None };
        let mut said: HashMap<String, String> = serde_json::from_str(&request.body).map_err(|_| Why::Late)?;
        let take = |field: &str| oidc::take(&access.attempts, said.get(field), site, browser, now);
        match request.op.as_str() {
            "/oidc/start" => {
                let Some(What::ToProvider { aim: aim @ Aim::SignIn { .. }, browser }) = take("attempt") else {
                    return Err(Why::Late);
                };
                let url = self
                    .protocol
                    .authorize(site, aim, browser, &access.attempts, request.whose(&asks), &Clock)
                    .await
                    .map_err(failure)?;
                Ok(Next::Authorize(url))
            }
            "/oidc/callback" => {
                let Some(What::AtProvider { aim: Aim::SignIn { to }, nonce, verifier, .. }) = take("state") else {
                    return Err(Why::Late);
                };
                let (who, asked_at) =
                    self.protocol.check(site, &mut said, &nonce, verifier, || Clock.now()).await.map_err(failure)?;
                let agent = request.agent();
                Ok(Next::SignIn(Box::new(SignIn { to, asks, agent, who, asked_at })))
            }
            _ => Err(Why::Late),
        }
    }
}

enum Next {
    Authorize(String),
    SignIn(Box<SignIn>),
}

struct SignIn {
    to: String,
    asks: Asks,
    agent: String,
    who: ProviderIdentity,
    asked_at: Option<Time>,
}

impl SignIn {
    fn open(self, db: &Store, site: &Site) -> Result<(String, Option<String>), Why> {
        let now = Clock.now();
        let (cookie, opening) = Opening::prepare(&self.asks, self.agent, now).map_err(|_| Why::Failed)?;
        db.write(
            |tx, out| {
                // Fetch ran without the Server lock. A logout, revocation or rotation must win.
                if let Some(me) = &self.asks.account
                    && store::session_hash(tx, me.session()?.id, now)? != Some(me.hash)
                {
                    return Ok(Err(Why::Late));
                }
                if opening.open_connected(tx, out, &self.who, std::slice::from_ref(site), self.asked_at)?.is_none() {
                    return Ok(Err(Why::Unknown));
                }
                Ok(Ok((format!("{}{}", site.address(), self.to), Some(cookie))))
            },
            |_| {},
        )
        .map_err(|_| Why::Failed)?
    }
}

/// A one-shot local continuation, never an RPC value or a browser input.
#[wasm_bindgen]
pub struct ProviderRedirect {
    db: Rc<Store>,
    site: Site,
    next: Result<Next, Why>,
}

#[wasm_bindgen]
impl ProviderRedirect {
    pub fn finish(self) -> Result<String, JsError> {
        let result = self.next.and_then(|next| match next {
            Next::Authorize(url) => Ok((url, None)),
            Next::SignIn(sign_in) => sign_in.open(&self.db, &self.site),
        });
        let reply = result.unwrap_or_else(|why| {
            let page = if why == Why::Late { "/login".into() } else { format!("{}/login", self.site.address()) };
            (why.back(&page), None)
        });
        serde_json::to_string(&reply).map_err(|_| JsError::new("Could not finish sign-in."))
    }
}
