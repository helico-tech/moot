//! A bucket or container belongs to the operator. Only a verified prefix belongs to this server.

mod config;
mod objects;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::Arc;

use futures_util::{StreamExt, TryStreamExt};
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt, PutMode};

use crate::auth;
use crate::store::{Error, Result, Store, uploads};

pub(crate) use config::check_setting;

/// The client can contain credentials. Never print it, its provider errors or signed URLs.
#[derive(Clone)]
struct Target {
    client: Arc<dyn ObjectStore>,
    location: String,
    prefix: String,
}

/// Startup selection. None means local files, never a fallback after an error.
#[derive(Clone, Default)]
pub struct Uploads {
    target: Option<Target>,
    initialize: bool,
}

#[derive(Clone)]
pub(crate) struct Remote {
    client: Arc<dyn ObjectStore>,
    root: Path,
}

impl fmt::Debug for Remote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Remote")
    }
}

const WRONG: &str = "These uploads do not belong to this server. Check the database and upload settings.";
const UNAVAILABLE: &str = "Cannot check the upload store. Check its location, permissions and connection.";
const INIT: &str = "New remote uploads need an empty prefix. Set MOOT_UPLOAD_INIT=1 on the first start only.";

impl Uploads {
    /// An isolated object store for the same HTTP and restart tests as the real adapters.
    pub fn in_memory() -> Self {
        let target = Target {
            client: Arc::new(object_store::memory::InMemory::new()),
            location: "memory".into(),
            prefix: "test".into(),
        };
        Self { target: Some(target), initialize: true }
    }

    /// Build the selected client without contacting storage or claiming a prefix.
    pub fn from_config(config: &crate::settings::Config, initialize: bool) -> std::result::Result<Self, &'static str> {
        let target = config::configured(config)?;
        if initialize && target.is_none() {
            return Err("Only remote uploads can be initialized.");
        }
        Ok(Self { target, initialize })
    }

    pub(crate) fn is_local(&self) -> bool {
        self.target.is_none()
    }

    pub(crate) async fn open(self, accounts: &Arc<Store>) -> Result<Option<Remote>> {
        let binding = accounts.read(uploads::binding).await?;
        let Some(target) = self.target else {
            return if binding.is_none() { Ok(None) } else { Err(Error::Start(WRONG.into())) };
        };
        let prefix = Path::from(target.prefix.as_str());
        let marker = prefix.clone().join("owner");
        let (identity, ready) = match binding {
            Some((location, identity, ready)) if location == target.location && auth::is_secret(&identity) => {
                (identity, ready)
            }
            Some(_) => return Err(Error::Start(WRONG.into())),
            None => {
                if !self.initialize {
                    return Err(Error::Start(INIT.into()));
                }
                if accounts.read(uploads::has_workspaces).await? {
                    return Err(Error::Start("Cannot switch an existing workspace to remote uploads.".into()));
                }
                empty(&target, &prefix).await?;
                let identity = auth::secret()?;
                let (location, saved) = (target.location.clone(), identity.clone());
                accounts.write(move |tx, _| uploads::bind(tx, &location, &saved)).await?;
                (identity, false)
            }
        };
        let expected = format!("moot uploads 1\n{identity}\n");
        if !owns(&target, &marker, &expected).await? {
            if ready || !self.initialize {
                return Err(Error::Start(if ready { WRONG } else { INIT }.into()));
            }
            empty(&target, &prefix).await?;
            // A lost reply and a concurrent claim both require reading the winner back.
            let _ = target.client.put_opts(&marker, expected.clone().into(), PutMode::Create.into()).await;
            if !owns(&target, &marker, &expected).await? {
                return Err(Error::Start(UNAVAILABLE.into()));
            }
        }
        if !ready {
            accounts.write(|tx, _| uploads::finish(tx)).await?;
        }
        Ok(Some(Remote { client: target.client, root: prefix.join(identity) }))
    }
}

async fn empty(target: &Target, prefix: &Path) -> Result<()> {
    match target.client.list(Some(prefix)).next().await {
        None => Ok(()),
        Some(Ok(_)) => Err(Error::Start(WRONG.into())),
        Some(Err(_)) => Err(Error::Start(UNAVAILABLE.into())),
    }
}

async fn owns(target: &Target, marker: &Path, expected: &str) -> Result<bool> {
    let found = match target.client.get(marker).await {
        Err(object_store::Error::NotFound { .. }) => return Ok(false),
        Err(_) => return Err(Error::Start(UNAVAILABLE.into())),
        Ok(found) => found,
    };
    if found.meta.size != expected.len() as u64 {
        return Err(Error::Start(WRONG.into()));
    }
    let bytes = found.bytes().await.map_err(|_| Error::Start(UNAVAILABLE.into()))?;
    if bytes != expected.as_bytes() {
        return Err(Error::Start(WRONG.into()));
    }
    Ok(true)
}

impl Remote {
    pub(crate) fn namespace(&self, workspace: i64) -> String {
        format!("{}/{workspace}", self.root)
    }

    /// Only after the local workspace can no longer be restored. Keep the tombstone on error.
    pub(crate) async fn purge(&self, workspace: i64) -> Result<()> {
        let all = self.list(workspace);
        futures_util::pin_mut!(all);
        while let Some((key, _, _)) = all.try_next().await? {
            self.remove(workspace, &key).await?;
        }
        Ok(())
    }
}
