//! The moot server. The Worker builds the same application modules without the native process.
#![cfg_attr(test, allow(clippy::disallowed_macros))]

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[path = "ops/access.rs"]
pub mod access;
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
#[path = "ops/attachments.rs"]
mod attachments;
#[cfg(target_arch = "wasm32")]
mod bucket;
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
#[path = "ops/chat.rs"]
pub mod chat;
pub mod counts;
#[path = "ops/directory.rs"]
pub mod directory;
#[path = "ops/download.rs"]
pub mod download;
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
#[path = "ops/history.rs"]
pub mod history;
pub mod identity;
#[path = "ops/membership.rs"]
pub mod membership;
#[cfg(target_arch = "wasm32")]
pub use identity as auth;
#[path = "ops/input.rs"]
pub mod input;
pub mod mcp_tools;
pub mod mentions;
#[path = "ops/preview.rs"]
pub mod preview;
pub mod push_protocol;
pub mod push_turns;
#[path = "ops/row.rs"]
pub mod row;
pub mod secrets;
pub mod text;
pub mod time;
pub mod webhook_protocol;
#[path = "ops/webhooks.rs"]
pub mod webhooks;
pub use text::{OURS, unseen};

#[cfg(target_arch = "wasm32")]
#[path = "store/worker.rs"]
pub mod store;
#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
pub use wasm::*;

pub fn openapi() -> &'static str {
    static DOCUMENT: std::sync::LazyLock<String> = std::sync::LazyLock::new(moot_api::openapi);
    DOCUMENT.as_str()
}

/// Of the server, and so of every surface.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
