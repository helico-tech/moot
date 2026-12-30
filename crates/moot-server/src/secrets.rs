//! The same secrets and stored hashes on both hosts. Only the source of random bytes differs.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use moot_api::ApiError;
use sha2::{Digest, Sha256};

fn random<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| crate::no_random())?;
    Ok(bytes)
}

/// Local Worker admission checks, until the entry point owns a RequestLog.
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
pub fn request_number() -> Result<moot_api::Number, ApiError> {
    Ok(moot_api::Number::of(u64::from_le_bytes(random()?)))
}

/// 32 random bytes in 43 characters: what a cookie, a token or a link holds.
pub fn secret() -> Result<String, ApiError> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// The key of an outgoing webhook, in the form that the libraries of Standard Webhooks take.
pub fn signing_key() -> Result<String, ApiError> {
    Ok(format!("{SIGNING_KEY}{}", STANDARD.encode(random::<32>()?)))
}

/// What stands before the base64 of a [`signing_key`].
pub const SIGNING_KEY: &str = "whsec_";

/// Whether a text looks like one of [`secret`].
pub fn is_secret(text: &str) -> bool {
    text.len() == 43 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What the workspaces are to know a new account by.
pub fn uid() -> Result<[u8; 16], ApiError> {
    random()
}

/// A socket may detect a new cookie after hibernation but must not carry a session lookup key.
#[cfg(target_arch = "wasm32")]
pub fn rotation(hash: &[u8; 32]) -> [u8; 32] {
    Sha256::digest(hash).into()
}

/// All that the database keeps of a secret.
pub fn hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret).into()
}
