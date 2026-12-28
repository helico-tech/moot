//! A bounded pool for the whole instance, not five Postgres sessions per workspace.
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{Connection, TransactionBehavior};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tokio_postgres::{Client, IsolationLevel};

use super::{Error, Result, Transaction, postgres::Database, schema::Schema};

pub(crate) struct Pool {
    database: Database,
    places: Semaphore,
    idle: Mutex<Vec<Client>>,
}

impl Pool {
    pub(crate) fn new(database: Database) -> Arc<Self> {
        Arc::new(Self { database, places: Semaphore::new(16), idle: Mutex::new(Vec::new()) })
    }

    fn take(&self) -> Result<Client> {
        let client = self.idle.lock().unwrap_or_else(PoisonError::into_inner).pop();
        match client {
            Some(client) if !client.is_closed() => Ok(client),
            _ => Handle::current().block_on(self.database.connect()).map_err(|why| Error::Start(why.into())),
        }
    }
}

pub(super) enum Backend {
    Sqlite(Connection),
    Postgres(Arc<Pool>, Schema),
}

impl Backend {
    /// Called only on a blocking worker, under the store's reader or writer mutex.
    pub(super) fn run<T>(
        &mut self,
        write: Option<&str>,
        create: bool,
        f: impl FnOnce(&Transaction) -> Result<T>,
    ) -> Result<T> {
        match self {
            Self::Sqlite(conn) => {
                let tx = if let Some(level) = write {
                    conn.pragma_update(None, "synchronous", level)?;
                    conn.transaction_with_behavior(TransactionBehavior::Immediate)?
                } else {
                    conn.transaction()?
                };
                let result = f(&Transaction::Sqlite(&tx))?;
                if write.is_some() {
                    tx.commit()?;
                }
                Ok(result)
            }
            Self::Postgres(pool, schema) => {
                let rt = Handle::current();
                let _place =
                    rt.block_on(pool.places.acquire()).map_err(|_| io::Error::other("Postgres pool closed"))?;
                if pool.database.uncertain() {
                    return Err(io::Error::other("Postgres commit not confirmed").into());
                }
                let mut client = pool.take()?;
                let mut start = client.build_transaction().isolation_level(IsolationLevel::ReadCommitted);
                if write.is_none() {
                    start = start.isolation_level(IsolationLevel::RepeatableRead).read_only(true);
                }
                let tx = rt.block_on(start.start()).map_err(database_error)?;
                if create {
                    rt.block_on(schema.migrate(&tx, true)).map_err(|why| Error::Start(why.into()))?;
                    rt.block_on(schema.bind_workspace(&tx)).map_err(|why| Error::Start(why.into()))?;
                } else {
                    rt.block_on(schema.select(&tx)).map_err(|why| Error::Start(why.into()))?;
                }
                if write.is_some() {
                    // A link command can write through a second process. Serialize before the first read,
                    // at READ COMMITTED, so the next statement sees the preceding writer's commit.
                    rt.block_on(tx.query_one("SELECT version FROM moot_schema WHERE singleton FOR UPDATE", &[]))
                        .map_err(database_error)?;
                }
                let result = f(&Transaction::Postgres(tx.client()));
                if result.is_ok() && write.is_some() {
                    // COMMIT of an aborted transaction can report success (ROLLBACK). Never publish its events.
                    rt.block_on(tx.simple_query("SELECT 1")).map_err(database_error)?;
                    if let Err(error) = rt.block_on(tx.commit()) {
                        if error.as_db_error().is_none() {
                            pool.database.commit_unknown();
                        }
                        return Err(database_error(error));
                    }
                } else {
                    rt.block_on(tx.rollback()).map_err(database_error)?;
                }
                pool.idle.lock().unwrap_or_else(PoisonError::into_inner).push(client);
                result
            }
        }
    }

    #[cfg(test)]
    pub(super) fn sqlite(&self) -> &Connection {
        match self {
            Self::Sqlite(conn) => conn,
            Self::Postgres(..) => panic!("expected a SQLite test database"),
        }
    }
}

fn database_error(error: tokio_postgres::Error) -> Error {
    if error.code() == Some(&tokio_postgres::error::SqlState::DISK_FULL) {
        io::Error::from(io::ErrorKind::StorageFull).into()
    } else {
        io::Error::other("Postgres transaction failed").into()
    }
}

#[cfg(test)]
mod tests {
    use moot_api::{EventBody, Time, Workspace};
    use tokio::task::JoinSet;

    use super::*;
    use crate::store::{Clock, Sent, Store, events_after, postgres::test_database};

    #[tokio::test]
    #[ignore = "scripts/test-postgres.sh cargo test -p moot-server --lib -- --ignored store::backend"]
    async fn concurrent_writers_and_replay_agree_after_rollback() {
        let db = test_database();
        let schema = Schema::Workspace(42);
        let mut client = db.connect().await.unwrap();
        let tx = client.transaction().await.unwrap();
        schema.migrate(&tx, true).await.unwrap();
        tx.commit().await.unwrap();
        let pool = Pool::new(db);
        let stores = [0, 1].map(|_| Store::postgres(pool.clone(), schema, Clock::default()));
        let mut writers = JoinSet::new();
        for i in 0..32 {
            let store = stores[i % 2].clone();
            writers.spawn(async move {
                let result = store
                    .write(move |tx, out| {
                        let name = format!("Team {i}");
                        tx.execute("UPDATE workspace SET name = ?1", [&name])?;
                        let workspace = Workspace {
                            id: 42,
                            address: "team".into(),
                            name,
                            general_channel_id: 1,
                            created_at: Time(0),
                        };
                        out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace }));
                        if i == 7 {
                            return Err(Error::Older);
                        }
                        Ok(())
                    })
                    .await;
                if i == 7 {
                    assert!(matches!(result, Err(Error::Older)));
                } else {
                    result.unwrap();
                }
            });
        }
        let mut cursor = 0;
        let mut seen = Vec::new();
        loop {
            let page = stores[0].read(move |tx| events_after(tx, 1, cursor, 3)).await.unwrap().unwrap();
            for (seq, text) in page.frames {
                assert_eq!(seq, seen.len() as i64 + 1);
                let event: serde_json::Value = serde_json::from_str(&text).unwrap();
                seen.push(event["data"]["workspace"]["name"].as_str().unwrap().to_owned());
            }
            cursor = page.seq;
            if !page.more && writers.is_empty() {
                break;
            }
            if let Some(result) = writers.join_next().await {
                result.unwrap();
            }
        }
        seen.sort();
        let mut expected: Vec<_> = (0..32).filter(|i| *i != 7).map(|i| format!("Team {i}")).collect();
        expected.sort();
        assert_eq!(seen, expected);
    }
}
