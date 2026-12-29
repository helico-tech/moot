//! A digest can be shared, but a retired object name can never be used again (ADR 0012).

use std::error::Error;
use std::io;
use std::sync::{Arc, Weak};

use futures_util::{StreamExt, stream};
use moot_api::{ApiError, File, Time};

use super::{Files, Temp, valid_digest};
use crate::log::event;
use crate::store::{self, NewFile, Store, uploads};
use crate::uploads::Remote;
use crate::{App, auth};

/// How many objects a clean-up checks in one transaction.
const BATCH: usize = 100;

impl Files {
    pub(crate) fn with_remote(mut self, remote: Option<Remote>, store: &Arc<Store>) -> Self {
        self.remote = remote.map(|remote| (remote, Arc::downgrade(store)));
        self
    }

    pub(super) async fn keep_remote(
        &self,
        app: &App,
        remote: &Remote,
        staged: Temp,
        user_id: i64,
        file: NewFile,
        now: Time,
    ) -> Result<File, ApiError> {
        let file = Arc::new(file);
        loop {
            app.still_open()?;
            let sha = file.sha256.clone();
            let checked = app.store.read(move |tx| uploads::key(tx, &sha)).await?;
            let shared = match &checked {
                Some(key) => remote.exists(self.workspace, key, file.size).await.map_err(store::Error::from)?,
                None => false,
            };

            let mut turn = self.turn.lock().await;
            app.still_open()?;
            let fresh = if shared {
                None
            } else {
                // Protect the new name from the sweep without holding up other uploads during the transfer.
                let key: String = auth::hash(&auth::secret()?).iter().map(|b| format!("{b:02x}")).collect();
                turn.insert(key.clone());
                drop(turn);
                let sent = remote.put(self.workspace, &key, &staged.path).await;
                turn = self.turn.lock().await;
                turn.remove(&key);
                sent.map_err(store::Error::from)?;
                app.still_open()?;
                Some(key)
            };

            // Only reuse or repair the generation we checked. A replacement repairs all earlier references too.
            let (upload, new) = (file.clone(), fresh.clone());
            let row = app
                .store
                .write(move |tx, _| {
                    if uploads::key(tx, &upload.sha256)? != checked {
                        return Ok(None);
                    }
                    if let Some(new) = new {
                        match checked {
                            Some(old) => uploads::replace(tx, &upload.sha256, &old, &new)?,
                            None => uploads::publish(tx, &upload.sha256, &new)?,
                        }
                    }
                    store::add_file(tx, user_id, &upload, now).map(Some)
                })
                .await;
            drop(turn);
            // A refusal or a changed mapping never published our fresh name. Leave uncertain commits to the sweep.
            if matches!(row, Ok(None) | Err(store::Error::Api(_)))
                && let Some(key) = fresh
            {
                self.discard(remote, &key).await;
            }
            // If the mapping changed during the network call, check its successor before sharing it.
            if let Some(row) = row? {
                return Ok(row);
            }
        }
    }

    pub(super) async fn remove_remote(&self, store: &Arc<Store>, remote: &Remote, all: Vec<String>) -> (i64, i64) {
        let mut batches = stream::iter(all).chunks(BATCH);
        let mut removed = 0;
        while let Some(batch) = batches.next().await {
            let turn = self.turn.lock().await;
            let retired = store
                .write(move |tx, _| {
                    let mut keys = Vec::new();
                    for sha in batch {
                        if let Some(key) = uploads::retire(tx, &sha)? {
                            keys.push(key);
                        }
                    }
                    Ok(keys)
                })
                .await;
            drop(turn);
            let keys = match retired {
                Ok(keys) => keys,
                Err(e) => {
                    self.not_cleaned(&e);
                    break;
                }
            };
            for key in keys {
                if self.discard(remote, &key).await {
                    removed += 1;
                }
            }
        }
        // A delete, unlike a listing, does not report the size.
        (removed, 0)
    }

    pub(super) async fn sweep(&self, store: &Arc<Store>, remote: &Remote, before: i64) -> store::Result<(i64, i64)> {
        let batches = remote.list(self.workspace).chunks(BATCH);
        futures_util::pin_mut!(batches);
        let mut removed = (0, 0);
        while let Some(batch) = batches.next().await {
            let mut old = batch.into_iter().collect::<io::Result<Vec<_>>>()?;
            let turn = self.turn.lock().await;
            old.retain(|(key, _, changed)| *changed <= before && !turn.contains(key));
            if old.is_empty() {
                continue;
            }
            let retired = store
                .write(move |tx, _| {
                    let mut keys = Vec::new();
                    for (key, size, _) in old {
                        if uploads::retire_orphan(tx, &key)? {
                            keys.push((key, size));
                        }
                    }
                    Ok(keys)
                })
                .await?;
            drop(turn);
            for (key, size) in retired {
                if self.discard(remote, &key).await {
                    removed.0 += 1;
                    removed.1 += size as i64;
                }
            }
        }
        Ok(removed)
    }

    async fn discard(&self, remote: &Remote, key: &str) -> bool {
        match remote.remove(self.workspace, key).await {
            Ok(()) => true,
            Err(e) => {
                self.not_cleaned(&e.into());
                false
            }
        }
    }

    fn not_cleaned(&self, e: &store::Error) {
        event::server::not_cleaned { what: "files", workspace: Some(self.workspace), cause: e.into() }.log();
    }
}

pub(super) async fn key(store: &Weak<Store>, sha256: &str) -> io::Result<String> {
    if !valid_digest(sha256) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let store = store.upgrade().ok_or(io::ErrorKind::NotFound)?;
    let sha256 = sha256.to_owned();
    let key = store.read(move |tx| uploads::key(tx, &sha256)).await.map_err(|_| io::ErrorKind::Other)?;
    key.filter(|value| valid_digest(value)).ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Axum wraps stream errors. Keep just the kind, never a provider's message or address.
pub(super) fn stream_error(e: axum::Error) -> io::Error {
    let mut cause = e.source();
    while let Some(error) = cause {
        if let Some(io) = error.downcast_ref::<io::Error>() {
            return io.kind().into();
        }
        cause = error.source();
    }
    io::ErrorKind::Other.into()
}
