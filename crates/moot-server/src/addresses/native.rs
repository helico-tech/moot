use super::*;
use crate::auth::{self, Still};
use crate::{App, files, upload::Coming};

impl Addresses {
    /// The key of a new one that takes a file, and when it ends.
    pub fn for_upload(
        &self,
        owner: (i64, i64),
        asks: &Asks,
        coming: crate::upload::Coming,
        now: Time,
    ) -> Result<(String, Time), ApiError> {
        self.add(owner, asks, For::Upload(coming), now)
    }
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
    let asks = app.files.addresses.download(key, file, app.clock.now())?;
    still_theirs(app, &asks).await?;
    Ok(asks)
}

/// An address that takes a file, in use. Nobody else can use it meanwhile. Dropped without [`Claim::used_up`] it is there again, so
/// whoever sent a form, or lost the line, can send the file to the same one.
pub struct Claim {
    files: std::sync::Arc<files::Files>,
    hash: [u8; 32],
    one: Option<Address<Asks>>,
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
