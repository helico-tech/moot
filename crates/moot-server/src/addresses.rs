//! Addresses with a key in them, for bytes that go without a session or a token: one takes a file, one gives a file. `file.upload` and
//! `file.download` hand them out. contract.md, section 7.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use moot_api::{ApiError, ErrorCode, Time};

use crate::auth::{self, Asks, Still};
use crate::{App, files};

/// How long one works.
const LASTS: i64 = 10 * 60_000;
/// How many one person can have. Then the one that ends first goes.
const MOST: usize = 1000;

/// What `file.upload` was told of the file that is to come.
#[derive(Debug, Clone)]
pub struct Coming {
    pub name: String,
    pub said: Option<String>,
    pub shown: Option<(u16, u16)>,
}

#[derive(Debug, Clone)]
enum For {
    Upload(Coming),
    /// The id of the file.
    Download(i64),
}

#[derive(Debug, Clone)]
struct Address {
    what: For,
    /// Who asked for it, and with what. When that ends, this ends.
    asks: Asks,
    until: Time,
}

/// Those of one workspace, by the hash of their key. A restart ends all of them.
#[derive(Debug, Default)]
pub struct Addresses(Mutex<HashMap<[u8; 32], Address>>);

impl Addresses {
    fn all(&self) -> MutexGuard<'_, HashMap<[u8; 32], Address>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The key of a new one that takes a file, and when it ends.
    pub fn for_upload(&self, asks: &Asks, coming: Coming, now: Time) -> Result<(String, Time), ApiError> {
        self.add(asks, For::Upload(coming), now)
    }

    /// The key of a new one that gives this file, and when it ends.
    pub fn for_download(&self, asks: &Asks, file: i64, now: Time) -> Result<(String, Time), ApiError> {
        self.add(asks, For::Download(file), now)
    }

    fn add(&self, asks: &Asks, what: For, now: Time) -> Result<(String, Time), ApiError> {
        let (key, until, me) = (auth::secret()?, Time(now.0 + LASTS), asks.caller()?.id);
        let mut all = self.all();
        all.retain(|_, one| one.until > now);
        let mine = || all.iter().filter(|(_, one)| one.asks.caller.as_ref().is_some_and(|who| who.id == me));
        if mine().count() >= MOST
            && let Some(first) = mine().min_by_key(|(_, one)| one.until).map(|(hash, _)| *hash)
        {
            all.remove(&first);
        }
        all.insert(auth::hash(&key), Address { what, asks: asks.clone(), until });
        Ok((key, until))
    }
}

/// The same for one that has ended, one that is for something else, and one that never was.
fn ended() -> ApiError {
    ApiError::new(ErrorCode::Gone, "This address has ended. Ask for a new one.")
}

/// Fails when whoever asked for the address is not signed in with the same key any more, or not in the workspace.
async fn still_theirs(app: &App, asks: &Asks) -> Result<(), ApiError> {
    match auth::still(app, asks.account.as_ref(), asks.caller()?).await? {
        Still::Here => Ok(()),
        Still::Renewed | Still::SignedOut | Still::Out => Err(ended()),
    }
}

/// Who asked for the address that gives this file.
pub async fn downloads(app: &App, key: &str, file: i64) -> Result<Asks, ApiError> {
    let found = app.files.addresses.all().get(&auth::hash(key)).cloned();
    let one = found.filter(|one| one.until > app.clock.now() && matches!(one.what, For::Download(id) if id == file));
    let asks = one.ok_or_else(ended)?.asks;
    still_theirs(app, &asks).await?;
    Ok(asks)
}

/// An address that takes a file, in use. Nobody else can use it meanwhile. Dropped without [`Claim::used_up`] it is there again, so
/// whoever sent a form, or lost the line, can send the file to the same one.
pub struct Claim {
    files: std::sync::Arc<files::Files>,
    hash: [u8; 32],
    one: Option<Address>,
    pub asks: Asks,
    pub coming: Coming,
}

impl Claim {
    pub async fn of(app: &App, key: &str) -> Result<Self, ApiError> {
        let hash = auth::hash(key);
        let one = {
            let mut all = app.files.addresses.all();
            let now = app.clock.now();
            let fits = all.get(&hash).is_some_and(|one| one.until > now && matches!(one.what, For::Upload(_)));
            if fits { all.remove(&hash) } else { None }
        };
        let one = one.ok_or_else(ended)?;
        let For::Upload(coming) = one.what.clone() else { return Err(ended()) };
        let asks = one.asks.clone();
        let mut claim = Self { files: app.files.clone(), hash, one: Some(one), asks, coming };
        if let Err(e) = still_theirs(app, &claim.asks).await {
            if e.code == ErrorCode::Gone {
                claim.used_up();
            }
            return Err(e);
        }
        Ok(claim)
    }

    /// It has taken a file, and takes no other one.
    pub fn used_up(&mut self) {
        self.one = None;
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(one) = self.one.take() {
            self.files.addresses.all().insert(self.hash, one);
        }
    }
}
