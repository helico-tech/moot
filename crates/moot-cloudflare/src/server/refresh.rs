//! Local browser refresh. Only the Server may supply the session or authorize a write.
use super::{Command, Database, Key, Request, Result, Server, response, unavailable};
use crate::push::Refresh;
use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_server::{
    Clock, identity,
    store::{self, Kind, lifecycle, push_expiry},
};
use serde_json::Value;
use wasm_bindgen::prelude::*;

impl Server {
    async fn refresh(&self, request: &Request, arm: Function) -> Result<Value> {
        let address = request.workspace.as_ref().filter(|_| request.op == "push.keep").ok_or_else(unavailable)?;
        let asks = Self::identify(&self.db, request, Clock.now())?;
        let key = self.db.read(|tx| lifecycle::route(tx, &address.to_lowercase()))?.unwrap_or_else(Key::nowhere);
        let command = |commit: Option<Refresh>| -> Result<Command> {
            Ok(Command::Refresh {
                principal: request.principal(&asks)?,
                site: request.site.clone(),
                content_type: request.content_type.clone(),
                body: request.body.clone().ok_or_else(unavailable)?,
                commit,
            })
        };
        // Authenticate in Workspace before any alarm write can disclose its existence.
        let checked: Result<(i64, Option<push_expiry::Off>)> = self.call(&key, command(None)?).await?;
        let result = async {
            let (user, off) = checked?;
            let me = asks.account()?;
            let session = me.session()?.id;
            // The alarm may not have reached this browser yet. A different sign-in
            // is not enough: only an ended session releases its own opt-out.
            if let Some(old) = &off
                && self.db.read(|tx| store::still_signed_in(tx, old.session, Clock.now()))?
            {
                return Err(store::pushes_off());
            }
            let guard =
                arm.call0(&JsValue::UNDEFINED).and_then(JsCast::dyn_into::<Promise>).map_err(|_| unavailable())?;
            JsFuture::from(guard).await.map_err(|_| unavailable())?;
            let now = Clock.now();
            let expires = self.db.write(
                |tx, _| {
                    if !store::session(tx, &me.hash, now)?
                        .is_some_and(|s| s.uid == me.uid && s.session_id() == Some(session))
                    {
                        return Err(identity::sign_in_first().into());
                    }
                    if let Some(old) = &off
                        && store::still_signed_in(tx, old.session, now)?
                    {
                        return Err(store::pushes_off().into());
                    }
                    push_expiry::watch(tx, &key, session, now)
                },
                |_| {},
            )?;
            self.call::<Result<Value>>(&key, command(Some(Refresh { user, expires, ended: off }))?).await?
        }
        .await;
        self.touch(&asks, request);
        result
    }
}

#[wasm_bindgen]
impl Database {
    pub fn refresh(&self, message: &str, binding: Function, arm: Function) -> Promise {
        let server = Server::new(self, binding);
        let request = serde_json::from_str::<Request>(message);
        future_to_promise(async move {
            let server = server.ok_or(JsValue::UNDEFINED)?;
            response(match request {
                Ok(request) if server.db.kind() == Kind::Server => server
                    .refresh(&request, arm)
                    .await
                    .map_err(|e| identity::way_in(e, Some(request.site), request.workspace.as_deref())),
                _ => Err(unavailable()),
            })
        })
    }
}
