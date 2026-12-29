//! Addresses with a key in them, for bytes that go without a session or a token: one takes a file, one gives a file. `file.upload` and
//! `file.download` hand them out. contract.md, section 7.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use moot_api::{ApiError, ErrorCode, Time};

use crate::{identity::Asks, secrets};

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{Claim, downloads};

/// How long one works.
const LASTS: i64 = 10 * 60_000;
/// How many one person can have. Then the one that ends first goes.
const MOST: usize = 1000;

#[derive(Debug, Clone)]
enum For {
    #[cfg(not(target_arch = "wasm32"))]
    Upload(crate::upload::Coming),
    /// The id of the file.
    Download(i64),
}

#[derive(Debug, Clone)]
struct Address<A> {
    owner: (i64, i64),
    what: For,
    /// Who asked for it, and with what. When that ends, this ends.
    asks: A,
    until: Time,
}

/// By the hash of their key. A restart ends all of them. The owner is (workspace id, user id).
#[derive(Debug)]
pub struct Addresses<A = Asks>(Mutex<HashMap<[u8; 32], Address<A>>>);

impl<A> Default for Addresses<A> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<A: Clone> Addresses<A> {
    fn all(&self) -> MutexGuard<'_, HashMap<[u8; 32], Address<A>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The key of a new one that gives this file, and when it ends.
    pub fn for_download(&self, owner: (i64, i64), asks: &A, file: i64, now: Time) -> Result<(String, Time), ApiError> {
        self.add(owner, asks, For::Download(file), now)
    }

    /// The caller must still check that the original login and workspace membership are live.
    pub fn download(&self, key: &str, file: i64, now: Time) -> Result<A, ApiError> {
        self.all()
            .get(&secrets::hash(key))
            .filter(|one| one.until > now && matches!(one.what, For::Download(id) if id == file))
            .map(|one| one.asks.clone())
            .ok_or_else(ended)
    }

    fn add(&self, owner: (i64, i64), asks: &A, what: For, now: Time) -> Result<(String, Time), ApiError> {
        let (key, until) = (secrets::secret()?, Time(now.0 + LASTS));
        let mut all = self.all();
        all.retain(|_, one| one.until > now);
        let mine = || all.iter().filter(|(_, one)| one.owner == owner);
        if mine().count() >= MOST
            && let Some(first) = mine().min_by_key(|(_, one)| one.until).map(|(hash, _)| *hash)
        {
            all.remove(&first);
        }
        all.insert(secrets::hash(&key), Address { owner, what, asks: asks.clone(), until });
        Ok((key, until))
    }
}

/// The same for one that has ended, one that is for something else, and one that never was.
pub fn ended() -> ApiError {
    ApiError::new(ErrorCode::Gone, "This address has ended. Ask for a new one.")
}
