//! The moot server. The Worker builds the same application modules without the native process.
#![cfg_attr(test, allow(clippy::disallowed_macros))]

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[path = "ops/access.rs"]
pub mod access;
pub mod addresses;
#[path = "ops/approval.rs"]
pub mod approval;
#[path = "ops/attachments.rs"]
pub mod attachments;
#[cfg(target_arch = "wasm32")]
mod bucket;
#[path = "ops/chat.rs"]
pub mod chat;
pub mod counts;
#[path = "ops/credentials.rs"]
pub mod credentials;
#[path = "ops/directory.rs"]
pub mod directory;
#[path = "ops/download.rs"]
pub mod download;
#[path = "ops/history.rs"]
pub mod history;
pub mod identity;
#[path = "ops/membership.rs"]
pub mod membership;
#[cfg(target_arch = "wasm32")]
pub use identity as auth;
#[path = "ops/input.rs"]
pub mod input;
#[path = "ops/invitations.rs"]
pub mod invitations;
pub mod mcp_tools;
pub mod mentions;
pub mod oidc;
#[path = "ops/preview.rs"]
pub mod preview;
#[path = "ops/profile.rs"]
pub mod profile;
pub mod push_protocol;
pub mod push_turns;
#[path = "ops/removal.rs"]
pub mod removal;
#[path = "ops/row.rs"]
pub mod row;
pub mod secrets;
pub mod session;
pub mod text;
pub mod time;
#[path = "ops/tokens.rs"]
pub mod tokens;
#[path = "ops/upload.rs"]
pub mod upload;
pub mod webhook_protocol;
#[path = "ops/webhooks.rs"]
pub mod webhooks;
#[path = "ops/workspace_tokens.rs"]
pub mod workspace_tokens;
pub use text::{OURS, unseen};

#[cfg(target_arch = "wasm32")]
extern crate worker_webauthn as webauthn_rs;
#[cfg(target_arch = "wasm32")]
pub mod passkeys;
#[cfg(target_arch = "wasm32")]
pub mod questions;
#[cfg(target_arch = "wasm32")]
#[path = "settings/worker.rs"]
pub mod settings;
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
