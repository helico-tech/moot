//! Private bindings called by the Worker, not HTTP routes. Native workspace builds need no JS tools.
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

use moot_api::Scope;
use wasm_bindgen::prelude::*;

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
