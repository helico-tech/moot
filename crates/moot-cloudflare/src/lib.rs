//! Private bindings called by the Worker, not HTTP routes. Native workspace builds need no JS tools.
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

mod server;
mod workspace;

use js_sys::Function;
use moot_api::{AskedHow, Scope};
use moot_server::log;
use moot_server::settings::{Config, InvalidBinding};
use moot_server::store::{Error, Kind, Store};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

fn binding(env: &JsValue, name: &str) -> Result<Option<String>, InvalidBinding> {
    let value = js_sys::Reflect::get(env, &name.into()).map_err(|_| InvalidBinding)?;
    if value.is_undefined() { Ok(None) } else { value.as_string().map(Some).ok_or(InvalidBinding) }
}

fn config(env: &JsValue) -> Result<Config, InvalidBinding> {
    Config::read(|name| binding(env, name))
}

#[cfg(feature = "worker-checks")]
fn database_size(measure: &Function) -> Result<u64, moot_api::ApiError> {
    let bytes = measure.call0(&JsValue::UNDEFINED).map_err(|_| server::unavailable())?;
    if !js_sys::Number::is_safe_integer(&bytes) {
        return Err(server::unavailable());
    }
    let bytes = bytes.as_f64().filter(|n| *n > 0.0).ok_or_else(server::unavailable)?;
    Ok(bytes as u64)
}

/// Read only bindings selected by the settings table. Return just the public values.
#[wasm_bindgen]
pub fn worker_settings(env: &JsValue) -> Result<js_sys::Array, JsError> {
    let config = config(env).map_err(|_| JsError::new("Invalid Worker settings."))?;
    Ok(js_sys::Array::of2(&config.url.into(), &(config.max_upload as f64).into()))
}

fn asked_how(bearer: bool, cli: bool) -> AskedHow {
    match (bearer, cli) {
        (false, _) => AskedHow::Web,
        (true, true) => AskedHow::Cli,
        (true, false) => AskedHow::Http,
    }
}

/// Owned and consumed by the entry point, never sent over RPC.
#[wasm_bindgen]
pub struct RequestLog {
    request: log::Request,
    site: Option<String>,
}

#[wasm_bindgen]
impl RequestLog {
    #[wasm_bindgen(constructor)]
    pub fn new(env: &JsValue, op: Option<String>, workspace: bool, post: bool, bearer: bool, cli: bool) -> Self {
        let config = config(env).ok();
        let how = asked_how(bearer, cli);
        let request = log::Request::begin(config.as_ref(), op.as_deref(), workspace, post, how);
        Self { request, site: config.map(|c| c.url) }
    }

    #[wasm_bindgen(getter)]
    pub fn number(&self) -> Option<String> {
        self.request.number().map(|number| number.to_string())
    }

    #[wasm_bindgen(getter)]
    pub fn site(&self) -> Option<String> {
        self.site.clone()
    }

    #[cfg(feature = "worker-checks")]
    pub fn temporary(&mut self, log: &str, slow: &str, expires: f64) {
        if expires.fract() == 0.0 && expires <= 9_007_199_254_740_991.0 {
            self.request.temporary(log, slow, moot_api::Time(expires as i64));
        }
    }

    pub fn apart(&mut self, ms: f64) {
        self.request.apart(ms as i64);
    }

    pub fn finish(self, status: u16, code: Option<String>, field: Option<String>) -> Option<String> {
        self.request.finish(status, code.as_deref(), field.as_deref(), None).0
    }

    /// Only the private Server's reply can provide context for an observation.
    #[cfg(feature = "worker-checks")]
    pub fn check_finish(
        self,
        status: u16,
        code: Option<String>,
        field: Option<String>,
        context: &str,
    ) -> js_sys::Array {
        let context = serde_json::from_str(context).ok();
        let (line, observation) = self.request.finish(status, code.as_deref(), field.as_deref(), context);
        js_sys::Array::of2(&line.into(), &observation.into())
    }
}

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

    pub fn limits(&self, resumed: bool) -> bool {
        matches!(moot_server::store::checks::limits(&self.0, resumed), Ok(true))
    }

    pub fn upgraded_limits(&self) -> bool {
        self.0.upgraded_limits().is_ok()
    }

    pub fn public_limits(&self, resumed: bool) -> bool {
        moot_server::store::checks::public_limits(&self.0, resumed).is_ok()
    }

    pub fn special_limits(&self, resumed: bool) -> bool {
        moot_server::store::checks::special_limits(&self.0, resumed).is_ok()
    }

    pub fn search_pages(&self) -> bool {
        matches!(moot_server::store::checks::search_pages(&self.0), Ok(true))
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
