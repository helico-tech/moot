//! Opening the Postgres schemas of one server. Only `serve` holds the lock and may migrate them.

use std::sync::Arc;

use tokio_postgres::Transaction;

use super::{Error, Result, Store, backend::Pool, postgres::Database, schema::Schema};
use crate::{Clock, auth};

pub(crate) struct Instance {
    pool: Arc<Pool>,
    database: Database,
    clock: Clock,
    pub(crate) identity: String,
}

fn start_error(why: &'static str) -> Error {
    Error::Start(why.into())
}

fn failed(_: tokio_postgres::Error) -> Error {
    start_error("Could not open or change the Postgres schemas. Check the database and its permissions.")
}

impl Database {
    /// A link command must not create or upgrade the database, even when the server is stopped.
    pub async fn beside(&self, clock: Clock) -> Result<Arc<Store>> {
        let mut client = self.connect().await.map_err(start_error)?;
        let tx = client.transaction().await.map_err(failed)?;
        let Some(version) = Schema::Server.inspect(&tx).await.map_err(start_error)? else {
            return Err(start_error("The Postgres server schema is missing. Check the database and start moot first."));
        };
        if version != Schema::Server.migrations().len() {
            return Err(Error::Older);
        }
        read_identity(&tx).await?;
        tx.commit().await.map_err(failed)?;
        Ok(Store::postgres(Pool::new(self.clone()), Schema::Server, clock))
    }

    /// The caller holds the instance lock from before this check until the server stops.
    pub(crate) async fn start(self, clock: Clock, initialize: bool) -> Result<(Instance, Arc<Store>)> {
        let mut client = self.connect().await.map_err(start_error)?;
        let tx = client.transaction().await.map_err(failed)?;
        let nowhere = Schema::Nowhere.inspect(&tx).await.map_err(start_error)?;
        if nowhere.is_some() {
            check_nowhere(&tx).await?;
        }
        let identity = match Schema::Server.inspect(&tx).await.map_err(start_error)? {
            Some(version) => {
                let identity = read_identity(&tx).await?;
                let pending = preflight(&tx).await?;
                if version < Schema::Server.migrations().len() {
                    Schema::Server.migrate(&tx, false).await.map_err(start_error)?;
                }
                for schema in pending {
                    schema.migrate(&tx, false).await.map_err(start_error)?;
                }
                identity
            }
            None if initialize => create(&tx).await?,
            None => {
                return Err(start_error(
                    "The Postgres server schema is missing. Check the database. For a new server set MOOT_POSTGRES_INIT=1.",
                ));
            }
        };
        if nowhere != Some(Schema::Nowhere.migrations().len()) {
            Schema::Nowhere.migrate(&tx, nowhere.is_none()).await.map_err(start_error)?;
        }
        tx.commit().await.map_err(failed)?;
        let pool = Pool::new(self.clone());
        let server = Store::postgres(pool.clone(), Schema::Server, clock.clone());
        Ok((Instance { pool, database: self, clock, identity }, server))
    }
}

async fn create(tx: &Transaction<'_>) -> Result<String> {
    let sql =
        "SELECT 1 FROM pg_catalog.pg_namespace WHERE pg_catalog.starts_with(nspname::text, 'moot_workspace_') LIMIT 1";
    if tx.query_opt(sql, &[]).await.map_err(failed)?.is_some() {
        return Err(start_error(
            "Postgres has workspace schemas but no server schema. Restore the server schema first.",
        ));
    }
    Schema::Server.migrate(tx, true).await.map_err(start_error)?;
    let identity = auth::secret()?;
    tx.execute("INSERT INTO moot_server.moot_instance VALUES (true, $1)", &[&identity]).await.map_err(failed)?;
    Ok(identity)
}

async fn read_identity(tx: &Transaction<'_>) -> Result<String> {
    let sql = "SELECT identity FROM moot_server.moot_instance WHERE singleton FOR SHARE";
    let row = tx.query_one(sql, &[]).await.map_err(failed)?;
    let identity: String = row.try_get(0).map_err(failed)?;
    if !auth::is_secret(&identity) {
        return Err(start_error("The Postgres server identity is invalid. Check the database."));
    }
    Ok(identity)
}

/// An unknown address must never expose even a single token, invite or other record.
async fn check_nowhere(tx: &Transaction<'_>) -> Result<()> {
    Schema::Nowhere.select(tx).await.map_err(start_error)?;
    let sql = "SELECT 1 FROM workspace WHERE id = 1 AND name = '' AND general_id IS NULL
        AND push_key IS NULL AND server_id IS NULL AND address IS NULL AND NOT EXISTS (
            SELECT 1 FROM users UNION ALL SELECT 1 FROM tokens UNION ALL SELECT 1 FROM invites
            UNION ALL SELECT 1 FROM channels UNION ALL SELECT 1 FROM members UNION ALL SELECT 1 FROM events
            UNION ALL SELECT 1 FROM messages UNION ALL SELECT 1 FROM reactions UNION ALL SELECT 1 FROM mentions
            UNION ALL SELECT 1 FROM files UNION ALL SELECT 1 FROM push_subscriptions UNION ALL SELECT 1 FROM webhooks
            UNION ALL SELECT 1 FROM actions UNION ALL SELECT 1 FROM upload_namespace UNION ALL SELECT 1 FROM upload_objects
        )";
    tx.query_one(sql, &[]).await.map_err(|_| start_error("The Postgres schema for unknown addresses is not empty."))?;
    Ok(())
}

/// Even a deleted workspace must belong to this role and not need a newer moot. Upgrade it only on restore.
async fn preflight(tx: &Transaction<'_>) -> Result<Vec<Schema>> {
    let sql = "SELECT 1 FROM pg_catalog.pg_namespace n WHERE pg_catalog.starts_with(n.nspname::text, 'moot_workspace_')
        AND NOT EXISTS (SELECT 1 FROM moot_server.workspaces w WHERE n.nspname::text = 'moot_workspace_' || w.id::text)
        LIMIT 1";
    if tx.query_opt(sql, &[]).await.map_err(failed)?.is_some() {
        return Err(start_error("A Postgres workspace schema has no matching reservation. Check the database."));
    }
    let sql = "SELECT id, ready, deleted_at IS NOT NULL FROM moot_server.workspaces ORDER BY id";
    let mut pending = Vec::new();
    for row in tx.query(sql, &[]).await.map_err(failed)? {
        let id = row.try_get(0).map_err(failed)?;
        let ready: bool = row.try_get(1).map_err(failed)?;
        let deleted: bool = row.try_get(2).map_err(failed)?;
        let schema = Schema::Workspace(id);
        match schema.inspect(tx).await.map_err(start_error)? {
            Some(version) if !deleted && version < schema.migrations().len() => pending.push(schema),
            None if ready && !deleted => {
                return Err(Error::Start(format!(
                    "The Postgres schema for workspace {id} is missing. Restore it first."
                )));
            }
            // A crash can leave a reservation before creation or a deleted row after the schema is gone.
            _ => {}
        }
    }
    Ok(pending)
}

impl Instance {
    /// A later connection must still point at the server we opened.
    async fn check_server(&self, tx: &Transaction<'_>) -> Result<()> {
        if Schema::Server.inspect(tx).await.map_err(start_error)? != Some(Schema::Server.migrations().len())
            || read_identity(tx).await? != self.identity
        {
            return Err(start_error("The Postgres server has changed. Check the database."));
        }
        Ok(())
    }

    pub(crate) fn nowhere(&self) -> Arc<Store> {
        Store::postgres(self.pool.clone(), Schema::Nowhere, self.clock.clone())
    }

    pub(crate) async fn exists(&self, id: i64) -> Result<bool> {
        let mut client = self.database.connect().await.map_err(start_error)?;
        let tx = client.transaction().await.map_err(failed)?;
        self.check_server(&tx).await?;
        let version = Schema::Workspace(id).inspect(&tx).await.map_err(start_error)?;
        tx.commit().await.map_err(failed)?;
        Ok(version.is_some())
    }

    pub(crate) fn workspace(&self, id: i64) -> Arc<Store> {
        Store::postgres(self.pool.clone(), Schema::Workspace(id), self.clock.clone())
    }

    pub(crate) async fn restore(&self, id: i64) -> Result<()> {
        let mut client = self.database.connect().await.map_err(start_error)?;
        let tx = client.transaction().await.map_err(failed)?;
        self.check_server(&tx).await?;
        Schema::Workspace(id).migrate(&tx, false).await.map_err(start_error)?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn remove(&self, id: i64) -> Result<()> {
        let mut client = self.database.connect().await.map_err(start_error)?;
        let tx = client.transaction().await.map_err(failed)?;
        self.check_server(&tx).await?;
        let schema = Schema::Workspace(id);
        if schema.inspect(&tx).await.map_err(start_error)?.is_some() {
            let name = schema.name().map_err(start_error)?;
            tx.batch_execute(&format!("DROP SCHEMA {name} CASCADE")).await.map_err(failed)?;
        }
        tx.commit().await.map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::postgres::test_database;

    #[tokio::test]
    #[ignore = "scripts/test-postgres.sh cargo test -p moot-server --lib -- --ignored store::instance"]
    async fn a_matching_schema_name_is_not_a_reservation() {
        // Use the guarded test socket, but not the database the other schema tests use.
        let admin = test_database().connect().await.unwrap();
        admin.batch_execute("CREATE DATABASE moot_instance_test TEMPLATE template0").await.map_err(failed).unwrap();
        let host = std::env::var("PGHOST").unwrap();
        let url = format!("postgresql:///moot_instance_test?user=postgres&host={host}&sslmode=disable");
        let db = Database::parse(&url).unwrap();
        let _lock = db.lock().await.unwrap();
        let (instance, _) = db.clone().start(Clock::default(), true).await.unwrap();
        let mut client = db.connect().await.unwrap();
        let reserve = "INSERT INTO moot_server.workspaces (id, address, name, created_at) VALUES (1, 'one', 'One', 1)";
        client.batch_execute(reserve).await.map_err(failed).unwrap();
        let tx = client.transaction().await.map_err(failed).unwrap();
        let schema = Schema::Workspace(1);
        schema.migrate(&tx, true).await.unwrap();
        schema.bind_workspace(&tx).await.unwrap();
        tx.commit().await.map_err(failed).unwrap();

        // The workspace committed just before a crash can be promoted on restart.
        assert!(instance.exists(1).await.unwrap());
        db.clone().start(Clock::default(), false).await.unwrap();
        client.batch_execute("DELETE FROM moot_server.workspaces").await.map_err(failed).unwrap();
        assert!(db.clone().start(Clock::default(), false).await.is_err());
        assert!(instance.remove(1).await.is_err());

        // The same server now holds the same id and address for a different creation.
        client.batch_execute(reserve).await.map_err(failed).unwrap();
        assert!(instance.exists(1).await.is_err());
        assert!(db.clone().start(Clock::default(), false).await.is_err());
        client
            .batch_execute("UPDATE moot_server.workspaces SET ready = true, deleted_at = 2")
            .await
            .map_err(failed)
            .unwrap();
        assert!(instance.restore(1).await.is_err());
        assert!(instance.remove(1).await.is_err());

        // Even the right reservation is not sufficient with a different instance identity.
        let sql = "UPDATE moot_workspace_1.moot_binding SET creation = (SELECT creation FROM moot_server.workspaces), instance = $1";
        client.execute(sql, &[&auth::secret().unwrap()]).await.map_err(failed).unwrap();
        assert!(instance.exists(1).await.is_err());
        assert!(instance.restore(1).await.is_err());
        assert!(instance.remove(1).await.is_err());
        assert!(db.clone().start(Clock::default(), false).await.is_err());
        client
            .execute("UPDATE moot_workspace_1.moot_binding SET instance = $1", &[&instance.identity])
            .await
            .map_err(failed)
            .unwrap();
        instance.remove(1).await.unwrap();
        instance.remove(1).await.unwrap();
        db.clone().start(Clock::default(), false).await.unwrap();

        client
            .batch_execute("INSERT INTO moot_nowhere.upload_namespace VALUES (1, 'not-empty')")
            .await
            .map_err(failed)
            .unwrap();
        assert!(db.start(Clock::default(), false).await.is_err());
    }
}
