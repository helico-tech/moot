//! A raw transfer lives in Server memory from admission until publication or refusal.
use super::{Database, Grant, Request, Result, Server, json, response, unavailable};
use crate::workspace::{Owner, Prepared, Staged, Stream, UploadPlan};
use js_sys::{Array, futures as wasm_bindgen_futures};
use moot_api::ErrorCode;
use moot_server::{Clock, addresses::Addresses, download, identity, input, secrets, store::Store, upload};
use serde::Deserialize;
use serde_json::Value;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

type Reply = std::result::Result<JsValue, JsValue>;

/// Recheck the session locally, without forwarding credentials to a replacement workspace.
fn stage_refused(db: &Store, request: &Request, keyed: bool) -> Reply {
    let asks = if keyed {
        identity::Asks::default()
    } else {
        Server::identify(db, request, Clock.now()).map_err(|_| JsValue::UNDEFINED)?
    };
    let error = Server::changed_workspace(&asks, keyed);
    response(Err(identity::way_in(error, Some(request.site.clone()), request.workspace.as_deref())))
}

#[wasm_bindgen]
impl Database {
    pub fn inline_stage_refused(&self, message: &str) -> Reply {
        let request: Request = serde_json::from_str(message).map_err(|_| JsValue::UNDEFINED)?;
        stage_refused(&self.0, &request, false)
    }
}

pub(super) async fn prepare(server: &mut Server, request: Request, addresses: Rc<Addresses<Grant>>) -> Reply {
    let login = request.login();
    let site = request.site.clone();
    let prepared = server
        .request(request, None, None)
        .await
        .and_then(|value| serde_json::from_value(value).map_err(|_| unavailable()));
    match prepared {
        Ok(Prepared::Inline(plan, content)) => {
            let plan = serde_json::to_string(&(plan, content)).map_err(|_| JsValue::UNDEFINED)?;
            Ok(server.file_plan("stage", plan))
        }
        Ok(Prepared::Address(Owner { key, membership }, coming)) => {
            // Issuing an address has no second Workspace turn, only a possible session renewal.
            if let Some((op, wait)) = server.log.as_ref().and_then(|log| log.pending_timing) {
                server.record_timing(&key, &op, wait);
            }
            let answer = (|| {
                let here = format!("{site}/{}", key.address);
                let owner = (key.id, membership.user);
                let grant = Grant { key, membership, login: login?.ok_or_else(unavailable)? };
                json(upload::address(&here, addresses.for_upload(owner, &grant, coming, Clock.now())?))
            })();
            if answer.is_ok() && server.log.as_ref().is_some_and(|log| log.upload_renewal.get() && log.run.is_some()) {
                return Ok(server.file_plan("issued", response(answer)?));
            }
            server.reply(answer)
        }
        Err(error) => server.reply(Err(error)),
    }
}

#[derive(Clone, Deserialize)]
pub(super) struct Headers {
    key: Option<String>,
    name: Option<String>,
    width: Option<String>,
    height: Option<String>,
    length: Option<String>,
}

struct Claim {
    addresses: Rc<Addresses<Grant>>,
    hash: [u8; 32],
    used: bool,
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.addresses.finish_upload(&self.hash, self.used, Clock.now());
    }
}

#[derive(Deserialize)]
struct Stored {
    intent: i64,
    name: String,
    sha256: String,
    size: u64,
    head: Vec<u8>,
}

/// Private Wasm handle. Neither the credentials nor the staging plan cross the public RPC.
#[wasm_bindgen]
pub struct Incoming {
    server: Server,
    request: Request,
    grant: Option<Grant>,
    claim: Option<Claim>,
    owner: Owner,
    coming: Result<upload::Coming>,
    length: Option<u64>,
    stored: Option<(Stored, UploadPlan)>,
}

/// Keep a long query string out of the private RPC. Apply the same naming rule as native exactly once.
#[wasm_bindgen]
pub fn upload_name(name: Option<String>) -> Option<String> {
    name.as_deref().map(moot_server::text::file_name)
}

pub(super) async fn start(
    mut server: Server,
    mut request: Request,
    headers: Headers,
    addresses: Rc<Addresses<Grant>>,
) -> Reply {
    let (claim, grant, granted) = if let Some(key) = headers.key {
        let hash = secrets::hash(&key);
        let (grant, coming) = match addresses.claim_upload(&hash, Clock.now()) {
            Ok(pair) => pair,
            Err(e) => return response(Err(e)),
        };
        (Some(Claim { addresses, hash, used: false }), Some(grant), Some(coming))
    } else {
        (None, None, None)
    };
    let length = headers.length.map(|n| n.parse().unwrap_or(u64::MAX));
    request.stream = Some(Box::new(Stream::Start { length }));
    let (owner, account, quota): (Owner, moot_server::store::Uid, Result<()>) =
        match server.request(request.clone(), None, grant.clone()).await {
            Ok(value) => serde_json::from_value(value).map_err(|_| JsValue::UNDEFINED)?,
            Err(error) => return response(Err(error)),
        };
    request.checked_workspace = Some(owner.key.clone());
    let coming = upload::raw(
        granted,
        request.content_type.as_deref(),
        headers.name,
        headers.width.as_deref(),
        headers.height.as_deref(),
    )
    .and_then(|coming| quota.map(|()| coming));
    let plan = serde_json::to_string(&(&owner, account)).map_err(|_| JsValue::UNDEFINED)?;
    let incoming = Incoming { server, request, grant, claim, owner, coming, length, stored: None };
    Ok(Array::of3(&"stream".into(), &plan.into(), &incoming.into()).into())
}

#[wasm_bindgen]
impl Incoming {
    /// A busy uploader gets the slot refusal before any header or body error.
    pub fn headers(&self) -> Reply {
        let coming = match &self.coming {
            Ok(coming) => coming,
            Err(error) => return response(Err(error.clone())),
        };
        let limit = self.request.max_upload.ok_or(JsValue::UNDEFINED)?;
        if self.length.is_some_and(|n| n > limit) {
            return response(Err(upload::too_big(&coming.name, limit)));
        }
        Ok(Array::of2(&self.length.map_or(JsValue::NULL, |n| JsValue::from(n as u32)), &(limit as u32).into()).into())
    }

    /// Only a definite lifecycle refusal can end a claim before the write starts.
    pub fn stage_refused(&mut self) -> Reply {
        if let Some(claim) = &mut self.claim {
            claim.used = true;
        }
        stage_refused(&self.server.db, &self.request, self.grant.is_some())
    }

    pub fn failure(&self, cause: &str) -> Reply {
        response(Err(match (cause, &self.coming) {
            ("empty", _) => upload::empty(),
            ("interrupted", _) => input::broke_off(),
            ("too_large", Ok(coming)) => {
                upload::too_big(&coming.name, self.request.max_upload.ok_or(JsValue::UNDEFINED)?)
            }
            _ => unavailable(),
        }))
    }

    /// A progress check has the same authority as inspection, without another attempt or quota check.
    pub async fn check(&mut self, binding: js_sys::Function) -> Reply {
        self.server.binding = binding;
        self.request.stream = Some(Box::new(Stream::Check { membership: self.owner.membership }));
        match self.server.request(self.request.clone(), None, self.grant.clone()).await {
            Ok(Value::Bool(true)) => Ok(JsValue::UNDEFINED),
            Ok(_) => response(Err(unavailable())),
            Err(error) => response(Err(error)),
        }
    }

    /// Only after the last byte do we know which existing object may be shared.
    // Each admission after R2 has its own Server turn. Never reuse the first turn's deadline.
    pub async fn inspect(&mut self, metadata: String, binding: js_sys::Function) -> Reply {
        self.server.binding = binding;
        let file: Stored = serde_json::from_str(&metadata).map_err(|_| JsValue::UNDEFINED)?;
        if !(1..=self.request.max_upload.ok_or(JsValue::UNDEFINED)?).contains(&file.size)
            || self.length.is_some_and(|n| n != file.size)
            || file.head.len() != upload::HEAD.min(file.size as usize)
            || !download::valid_digest(&file.name)
            || !download::valid_digest(&file.sha256)
        {
            return response(Err(unavailable()));
        }
        self.request.stream = Some(Box::new(Stream::Inspect {
            membership: self.owner.membership,
            size: file.size,
            digest: file.sha256.clone(),
        }));
        let plan: UploadPlan = match self.server.request(self.request.clone(), None, self.grant.clone()).await {
            Ok(value) => serde_json::from_value(value).map_err(|_| JsValue::UNDEFINED)?,
            Err(error) => return response(Err(error)),
        };
        let checked = plan.checked.as_deref().map_or(JsValue::NULL, JsValue::from);
        self.stored = Some((file, plan));
        Ok(Array::of1(&checked).into())
    }

    pub async fn publish(&mut self, shared: bool, binding: js_sys::Function) -> Reply {
        self.server.binding = binding;
        let (file, plan) = self.stored.take().ok_or(JsValue::UNDEFINED)?;
        let coming = self.coming.clone().map_err(|_| JsValue::UNDEFINED)?;
        self.request.stream = Some(Box::new(Stream::Publish { coming, head: file.head, size: file.size }));
        let name = if shared { plan.checked.clone().ok_or(JsValue::UNDEFINED)? } else { file.name };
        let staged = Box::new(Staged { plan, name, intent: (!shared).then_some(file.intent) });
        let used = self.claim.as_mut().map(|one| &mut one.used);
        publish(&mut self.server, self.request.clone(), staged, self.grant.clone(), used).await
    }
}

/// Local admission failures cannot have committed. After dispatch, only an explicit
/// refusal or a stale mapping (null) can release the claim and discard the fresh object.
pub(super) async fn publish(
    server: &mut Server,
    request: Request,
    staged: Box<Staged>,
    grant: Option<Grant>,
    used: Option<&mut bool>,
) -> Reply {
    let mut unkeyed = false;
    let dispatched = used.unwrap_or(&mut unkeyed);
    let answer = server.request(request, Some((staged, dispatched)), grant).await;
    let refusal = match answer {
        Ok(Value::Null) => unavailable(),
        Err(error) if !*dispatched => error,
        Err(error)
            if matches!(
                error.code,
                ErrorCode::Unauthorized
                    | ErrorCode::Forbidden
                    | ErrorCode::NotFound
                    | ErrorCode::TooLarge
                    | ErrorCode::Gone
            ) =>
        {
            error
        }
        other => return response(other),
    };
    *dispatched = false;
    Ok(Array::of2(&"discard".into(), &response(Err(refusal))?).into())
}
