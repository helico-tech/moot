use super::*;
use crate::auth::{self, Still};
use crate::{App, files};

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
    used: bool,
    clock: crate::Clock,
    pub asks: Asks,
    pub coming: Coming,
}

impl Claim {
    pub async fn of(app: &App, key: &str) -> Result<Self, ApiError> {
        let hash = auth::hash(key);
        let (asks, coming) = app.files.addresses.claim_upload(&hash, app.clock.now())?;
        let mut claim = Self { files: app.files.clone(), hash, used: false, clock: app.clock.clone(), asks, coming };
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
        self.used = true;
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.files.addresses.finish_upload(&self.hash, self.used, self.clock.now());
    }
}
