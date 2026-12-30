//! Private bindings called by the Worker, not HTTP routes. Native workspace builds need no JS tools.
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

#[cfg(feature = "worker-checks")]
mod mcp;
mod push;
mod server;
mod webhooks;
mod workspace;

use js_sys::Function;
use moot_api::Scope;
use moot_server::store::{Error, Kind, Store};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Held by one Durable Object, never returned over RPC.
#[wasm_bindgen]
pub struct Database(Rc<Store>);

#[wasm_bindgen]
impl Database {
    #[wasm_bindgen(getter)]
    pub fn version(&self) -> usize {
        self.0.version()
    }

    pub fn empty(exec: Function) -> Result<bool, JsError> {
        moot_server::store::empty(&exec).map_err(|_| JsError::new("Could not inspect storage."))
    }

    #[wasm_bindgen(constructor)]
    pub fn new(kind: &str, run: Function, exec: Function) -> Result<Self, JsError> {
        let database = match kind {
            "server" => Kind::Server,
            "workspace" => Kind::Workspace,
            _ => return Err(JsError::new("Unknown database kind")),
        };
        Store::open(database, run, exec).map(Rc::new).map(Self).map_err(|e| {
            JsError::new(match e {
                Error::Newer => "This database needs a newer moot.",
                Error::WrongSchema => "This is not the expected moot database.",
                _ => "Could not open the database.",
            })
        })
    }
}

#[cfg(feature = "worker-checks")]
#[wasm_bindgen]
impl Database {
    pub fn values(&self) -> bool {
        moot_server::store::checks::values(&self.0).is_ok()
    }

    pub fn ordered(&self) -> bool {
        matches!(moot_server::store::checks::ordered(&self.0), Ok(true))
    }

    pub fn search_pages(&self) -> bool {
        matches!(moot_server::store::checks::search_pages(&self.0), Ok(true))
    }

    pub fn push_protocol(&self) -> bool {
        use moot_server::store::checks::push;
        let Ok(Some(ready)) = self.0.write(push::prepare, |_| {}) else { return false };
        push::verify(ready, moot_server::Clock.now()).is_some()
    }

    pub fn upgraded_limits(&self) -> bool {
        self.0.upgraded_limits().is_ok()
    }

    pub fn webhook_limits(&self, resumed: bool) -> bool {
        moot_server::store::checks::webhooks::limits(&self.0, resumed).is_ok()
    }

    pub fn webhook_step(&self, step: &str) -> bool {
        use moot_server::store::checks;
        matches!(self.0.write(|tx, out| checks::webhooks::run(tx, out, step), |_| {}), Ok(true))
    }

    pub fn signed_post(&self, now: i64) -> Result<String, JsError> {
        use moot_server::store::checks;
        self.0
            .read(|tx| checks::webhooks::signed_post(tx, moot_api::Time(now)))
            .map_err(|_| JsError::new("Could not prepare the test post."))
    }

    pub fn rename(&self, index: usize, publish: Function) -> bool {
        use moot_server::store::{Live, checks};
        let result = self.0.write(
            |tx, out| checks::rename(tx, out, index, Error::Value),
            |live| {
                if let Live::Event(frame) = live {
                    let _ = publish.call1(&JsValue::UNDEFINED, &frame.text.into());
                }
            },
        );
        result.is_ok()
    }

    pub fn replay(&self, since: u32) -> Result<js_sys::Array, JsError> {
        let page = self
            .0
            .read(|tx| moot_server::store::events_after(tx, 1, i64::from(since), 3))
            .map_err(|_| JsError::new("Read failed"))?
            .ok_or_else(|| JsError::new("Reset"))?;
        let frames: js_sys::Array = page.frames.into_iter().map(|(_, text)| JsValue::from(text)).collect();
        Ok(js_sys::Array::of3(&(page.seq as f64).into(), &page.more.into(), &frames))
    }
}

/// Which object owns this operation or browser step. Not an admission decision.
#[wasm_bindgen]
pub fn scope(id: &str) -> Option<String> {
    let name = match moot_server::row::find(id)?.scope {
        Scope::Server => "server",
        Scope::Workspace => "workspace",
    };
    Some(name.into())
}

/// The same document served by the native router, generated from the operation table.
#[wasm_bindgen]
pub fn openapi() -> String {
    moot_server::openapi().to_owned()
}

/// The host has supplied synthetic operation results, not credentials or a dispatch path.
#[cfg(feature = "worker-checks")]
#[wasm_bindgen]
pub fn mcp_tools(workspace: bool, calls: &str) -> Result<String, JsError> {
    use moot_server::mcp_tools::{INSTRUCTIONS, answer, catalogue, resolve};
    use serde_json::{Value, json};

    let scope = if workspace { Scope::Workspace } else { Scope::Server };
    let calls: Vec<(String, Result<Value, moot_api::ApiError>)> = serde_json::from_str(calls)?;
    let answers: Vec<_> = calls
        .into_iter()
        .map(|(name, result)| match resolve(scope, &name) {
            Ok(row) => json!([row.id, answer(row, result)]),
            Err(error) => json!(error),
        })
        .collect();
    Ok(json!({"instructions": INSTRUCTIONS, "catalogue": catalogue(scope), "answers": answers}).to_string())
}
