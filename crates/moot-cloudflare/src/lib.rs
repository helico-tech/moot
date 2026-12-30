//! Private bindings called by the Worker, not HTTP routes. Native workspace builds need no JS tools.
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

#[cfg(feature = "worker-checks")]
mod check_provider;
mod server;
mod workspace;

use js_sys::Function;
use moot_api::Scope;
use moot_server::{
    Clock,
    passkeys::Attempts,
    questions::Questions,
    settings::{self, InvalidBinding, Login},
    store::{Error, Kind, Store, access_keys::Keys},
};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Held by one Durable Object, never returned over RPC.
#[wasm_bindgen]
pub struct Database(Rc<Store>, Option<Rc<Access>>);

/// Private to a configured Server. Eviction drops every challenge, question and answer.
struct Access {
    attempts: Attempts,
    questions: Questions,
    keys: Keys,
    provider: Option<server::provider::Provider>,
}

/// Only the public address binding name crosses this boundary.
#[wasm_bindgen]
pub fn address_setting() -> String {
    settings::URL.to_string()
}

/// Opaque to JS. Validate the bindings before even opening (and possibly migrating) storage.
#[wasm_bindgen]
pub struct ServerSettings {
    site: String,
    setup: String,
    rescue: String,
    provider: Option<server::provider::Provider>,
}

#[wasm_bindgen]
impl ServerSettings {
    #[wasm_bindgen(constructor)]
    pub fn new(env: &JsValue, http: Option<Function>) -> Result<Self, JsError> {
        let invalid = |_| JsError::new("Invalid Server settings.");
        let get = |name: &str| {
            let value = js_sys::Reflect::get(env, &name.into()).map_err(|_| InvalidBinding)?;
            if value.is_undefined() { Ok(None) } else { value.as_string().map(Some).ok_or(InvalidBinding) }
        };
        let login = Login::read(get).map_err(invalid)?;
        let provider = login.map(|login| server::provider::Provider::new(login, http)).transpose().map_err(invalid)?;
        Ok(Self {
            site: get(settings::URL).map_err(invalid)?.ok_or_else(|| invalid(InvalidBinding))?,
            setup: get(settings::SETUP).map_err(invalid)?.unwrap_or_default(),
            rescue: get(settings::RESCUE).map_err(invalid)?.unwrap_or_default(),
            provider,
        })
    }
}

#[wasm_bindgen]
impl Database {
    #[wasm_bindgen(getter)]
    pub fn version(&self) -> usize {
        self.0.version()
    }

    /// Only a deadline crosses into JS, never an attempt, question or answer.
    pub fn memory_until(&self) -> f64 {
        self.1.as_ref().map_or(0.0, |access| access.attempts.memory_until().max(access.questions.memory_until()) as f64)
    }

    /// Run once with trusted bindings in the Server constructor, never from a request body.
    pub fn configure(&mut self, settings: ServerSettings, version: &str) -> Result<(), JsError> {
        if self.0.kind() != Kind::Server || self.1.is_some() {
            return Err(JsError::new("Could not check access settings."));
        }
        let ServerSettings { site, setup, rescue, provider } = settings;
        let keys = self
            .0
            .write(|tx, _| Keys::configure(tx, &setup, &rescue, version, &site, Clock.now()), |_| {})
            .map_err(|_| JsError::new("Could not check access settings."))?;
        self.1 =
            Some(Rc::new(Access { attempts: Attempts::default(), questions: Questions::default(), keys, provider }));
        Ok(())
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
        Store::open(database, run, exec).map(|store| Self(Rc::new(store), None)).map_err(|e| {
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
