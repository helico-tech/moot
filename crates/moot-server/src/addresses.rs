//! Addresses with a key in them, for bytes that go without a session or a token: one takes a file, one gives a file. `file.upload` and
//! `file.download` hand them out. contract.md, section 7.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use moot_api::{ApiError, ErrorCode, Time};

use crate::{identity::Asks, secrets, upload::Coming};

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
    Upload {
        coming: Coming,
        busy: bool,
    },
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
pub struct Addresses<A = Asks> {
    all: Mutex<HashMap<[u8; 32], Address<A>>>,
    #[cfg(target_arch = "wasm32")]
    until: std::cell::Cell<i64>,
}

impl<A> Default for Addresses<A> {
    fn default() -> Self {
        Self {
            all: Mutex::default(),
            #[cfg(target_arch = "wasm32")]
            until: std::cell::Cell::new(0),
        }
    }
}

impl<A: Clone> Addresses<A> {
    fn all(&self) -> MutexGuard<'_, HashMap<[u8; 32], Address<A>>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The Worker also asks after unrelated requests. Never scan the book on a read.
    #[cfg(target_arch = "wasm32")]
    pub fn memory_until(&self) -> i64 {
        self.until.get()
    }

    #[cfg(target_arch = "wasm32")]
    fn refresh_deadline(&self, all: &HashMap<[u8; 32], Address<A>>) {
        self.until.set(all.values().map(|one| one.until.0).max().unwrap_or(0));
    }

    pub fn for_upload(
        &self,
        owner: (i64, i64),
        asks: &A,
        coming: Coming,
        now: Time,
    ) -> Result<(String, Time), ApiError> {
        self.add(owner, asks, For::Upload { coming, busy: false }, now)
    }

    /// Keep a busy address in the book so it still counts towards its owner's limit.
    pub fn claim_upload(&self, hash: &[u8; 32], now: Time) -> Result<(A, Coming), ApiError> {
        let mut all = self.all();
        let one = all.get_mut(hash).filter(|one| one.until > now).ok_or_else(ended)?;
        let For::Upload { coming, busy } = &mut one.what else { return Err(ended()) };
        if *busy {
            return Err(ended());
        }
        *busy = true;
        Ok((one.asks.clone(), coming.clone()))
    }

    /// A refusal must neither extend the lifetime nor put an evicted address back.
    pub fn finish_upload(&self, hash: &[u8; 32], used: bool, now: Time) {
        let mut all = self.all();
        if let Some(Address { what: For::Upload { busy, .. }, until, .. }) = all.get_mut(hash) {
            if used || *until <= now {
                #[cfg(target_arch = "wasm32")]
                let latest = until.0 == self.until.get();
                all.remove(hash);
                #[cfg(target_arch = "wasm32")]
                if latest {
                    self.refresh_deadline(&all);
                }
            } else {
                *busy = false;
            }
        }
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
        #[cfg(target_arch = "wasm32")]
        if until.0 >= self.until.get() {
            self.until.set(until.0);
        } else {
            // A clock change can put the new deadline before an evicted one.
            self.refresh_deadline(&all);
        }
        Ok((key, until))
    }
}

/// The same for one that has ended, one that is for something else, and one that never was.
pub fn ended() -> ApiError {
    ApiError::new(ErrorCode::Gone, "This address has ended. Ask for a new one.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_upload_does_not_restore_an_expired_address() {
        let book = Addresses::default();
        let coming = Coming { name: "plan".into(), said: None, shown: None };
        let (key, until) = book.for_upload((1, 1), &(), coming, Time(0)).unwrap();
        let hash = secrets::hash(&key);
        book.claim_upload(&hash, Time(1)).unwrap();
        book.finish_upload(&hash, false, until);
        assert!(book.all().is_empty());
    }

    #[test]
    fn refusing_a_busy_upload_cannot_restore_an_evicted_address() {
        let book = Addresses::default();
        let me = (1, 1);
        let coming = Coming { name: "plan".into(), said: None, shown: None };
        let (key, _) = book.for_upload(me, &(), coming, Time(0)).unwrap();
        let hash = secrets::hash(&key);
        book.claim_upload(&hash, Time(1)).unwrap();
        assert_eq!(book.claim_upload(&hash, Time(1)).unwrap_err().code, ErrorCode::Gone);
        for _ in 0..MOST {
            book.for_download(me, &(), 1, Time(2)).unwrap();
        }
        book.finish_upload(&hash, false, Time(3));
        assert_eq!(book.claim_upload(&hash, Time(3)).unwrap_err().code, ErrorCode::Gone);
        assert_eq!(book.all().len(), MOST);
    }
}
