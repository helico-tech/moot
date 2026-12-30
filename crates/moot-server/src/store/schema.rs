//! A Postgres schema has one owner and a recorded identity. A missing workspace is
//! not a new workspace: only the creation path may initialize one.
use tokio_postgres::Transaction;

#[derive(Clone, Copy)]
pub(super) enum Schema {
    Server,
    Nowhere,
    Workspace(i64),
}

const FAILED: &str = "Could not check the Postgres schema. Check the database and its permissions.";
const WRONG: &str = "This is not the expected moot schema. Check the database and its owner.";
const NEWER: &str = "This Postgres schema needs a newer moot. Upgrade moot first.";

impl Schema {
    pub(super) fn name(self) -> Result<String, &'static str> {
        match self {
            Self::Server => Ok("moot_server".into()),
            Self::Nowhere => Ok("moot_nowhere".into()),
            Self::Workspace(id) if id > 0 => Ok(format!("moot_workspace_{id}")),
            Self::Workspace(_) => Err(WRONG),
        }
    }

    pub(super) fn migrations(self) -> &'static [&'static str] {
        match self {
            Self::Server => &[include_str!("../../migrations/postgres/server/0001_server.sql")],
            Self::Nowhere | Self::Workspace(_) => &[
                include_str!("../../migrations/postgres/workspace/0001_workspace.sql"),
                include_str!("../../migrations/postgres/workspace/0002_upload_quota.sql"),
                include_str!("../../migrations/postgres/workspace/0003_bot_renames.sql"),
            ],
        }
    }

    // Explicit pg_temp last: temporary tables must not shadow the schema's tables.
    pub(super) async fn select(self, tx: &Transaction<'_>) -> Result<(), &'static str> {
        let path = format!("{}, pg_temp", self.name()?);
        tx.query_one("SELECT pg_catalog.set_config('search_path', $1, true)", &[&path]).await.map_err(|_| FAILED)?;
        Ok(())
    }

    /// Check every retained schema before applying any migrations. Do not repair a
    /// missing version record or adopt an unrelated schema with the same name.
    pub(super) async fn inspect(self, tx: &Transaction<'_>) -> Result<Option<usize>, &'static str> {
        let name = self.name()?;
        let sql = "SELECT nspowner = current_user::regrole FROM pg_catalog.pg_namespace WHERE nspname::text = $1";
        let Some(row) = tx.query_opt(sql, &[&name]).await.map_err(|_| FAILED)? else { return Ok(None) };
        if !row.try_get::<_, bool>(0).map_err(|_| FAILED)? {
            return Err(WRONG);
        }
        let sql = format!("SELECT identity, version FROM {name}.moot_schema WHERE singleton");
        let row = tx.query_one(&sql, &[]).await.map_err(|_| WRONG)?;
        let version = row.try_get::<_, i32>(1).map_err(|_| WRONG)?;
        if row.try_get::<_, String>(0).map_err(|_| WRONG)? != name || version < 1 {
            return Err(WRONG);
        }
        let version = version as usize;
        if version > self.migrations().len() {
            return Err(NEWER);
        }
        if let Self::Workspace(id) = self {
            // A schema with this name may be left over from a different instance or an earlier reservation.
            let sql = format!(
                "SELECT 1 FROM {name}.moot_binding b, moot_server.moot_instance s, moot_server.workspaces w
                 WHERE b.singleton AND s.singleton AND w.id = $1
                   AND b.instance COLLATE \"C\" = s.identity AND b.creation COLLATE \"C\" = w.creation FOR SHARE"
            );
            tx.query_one(&sql, &[&id]).await.map_err(|_| WRONG)?;
        }
        Ok(Some(version))
    }

    /// Only in the transaction that creates a workspace and writes its first records. Never rebind an old schema.
    pub(super) async fn bind_workspace(&self, tx: &Transaction<'_>) -> Result<(), &'static str> {
        let Self::Workspace(id) = *self else { return Err(WRONG) };
        let name = self.name()?;
        if Self::Server.inspect(tx).await? != Some(Self::Server.migrations().len()) {
            return Err(WRONG);
        }
        let sql = "SELECT s.identity, w.creation FROM moot_server.moot_instance s, moot_server.workspaces w
                   WHERE s.singleton AND w.id = $1 AND NOT w.ready AND w.deleted_at IS NULL FOR SHARE";
        let row = tx.query_one(sql, &[&id]).await.map_err(|_| WRONG)?;
        let instance: String = row.try_get(0).map_err(|_| WRONG)?;
        let creation: String = row.try_get(1).map_err(|_| WRONG)?;
        if !crate::auth::is_secret(&instance) || creation.is_empty() {
            return Err(WRONG);
        }
        let sql = format!(
            "CREATE TABLE {name}.moot_binding (
                singleton boolean PRIMARY KEY CHECK (singleton), instance text NOT NULL, creation text NOT NULL
            )"
        );
        tx.batch_execute(&sql).await.map_err(|_| FAILED)?;
        let sql = format!("INSERT INTO {name}.moot_binding VALUES (true, $1, $2)");
        tx.execute(&sql, &[&instance, &creation]).await.map_err(|_| FAILED)?;
        Ok(())
    }

    /// The caller commits the creation and the workspace's initial records together.
    pub(super) async fn migrate(self, tx: &Transaction<'_>, create: bool) -> Result<(), &'static str> {
        let name = self.name()?;
        let version = match (self.inspect(tx).await?, create) {
            (None, true) => {
                let sql = format!("CREATE SCHEMA {name}; REVOKE ALL ON SCHEMA {name} FROM PUBLIC;
                    CREATE TABLE {name}.moot_schema (
                        singleton boolean PRIMARY KEY CHECK (singleton), identity text NOT NULL, version integer NOT NULL
                    )");
                tx.batch_execute(&sql).await.map_err(|_| FAILED)?;
                let sql = format!("INSERT INTO {name}.moot_schema VALUES (true, $1, 0)");
                tx.execute(&sql, &[&name]).await.map_err(|_| FAILED)?;
                0
            }
            (Some(version), false) => version,
            _ => return Err(WRONG),
        };
        self.select(tx).await?;
        for (index, sql) in self.migrations().iter().enumerate().skip(version) {
            tx.batch_execute(sql).await.map_err(|_| FAILED)?;
            tx.execute("UPDATE moot_schema SET version = $1", &[&((index + 1) as i32)]).await.map_err(|_| FAILED)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{NEWER, Schema, WRONG};
    use crate::store::postgres::test_database;

    #[tokio::test]
    #[ignore = "scripts/test-postgres.sh cargo test -p moot-server --lib -- --ignored store::schema"]
    async fn a_workspace_is_never_silently_adopted_or_recreated() {
        let mut client = test_database().connect().await.unwrap();
        let tx = client.transaction().await.unwrap();
        let (server, one, two) = (Schema::Server, Schema::Workspace(1), Schema::Workspace(2));
        server.migrate(&tx, true).await.unwrap();
        let instance = crate::auth::secret().unwrap();
        tx.execute("INSERT INTO moot_instance VALUES (true, $1)", &[&instance]).await.unwrap();
        tx.batch_execute(
            "INSERT INTO workspaces (id, address, name, created_at)
            VALUES (1, 'one', 'One', 1), (2, 'two', 'Two', 2)",
        )
        .await
        .unwrap();
        assert_eq!(one.migrate(&tx, false).await, Err(WRONG));
        one.migrate(&tx, true).await.unwrap();
        one.bind_workspace(&tx).await.unwrap();
        assert_eq!(one.migrate(&tx, true).await, Err(WRONG));
        tx.execute("UPDATE workspace SET created_at = 1", &[]).await.unwrap();
        two.migrate(&tx, true).await.unwrap();
        tx.execute("UPDATE moot_server.workspaces SET ready = true WHERE id = 2", &[]).await.unwrap();
        assert_eq!(two.bind_workspace(&tx).await, Err(WRONG));
        tx.execute("UPDATE moot_server.workspaces SET ready = false WHERE id = 2", &[]).await.unwrap();
        two.bind_workspace(&tx).await.unwrap();
        tx.execute("UPDATE workspace SET created_at = 2", &[]).await.unwrap();
        for (schema, id) in [(one, 1_i64), (two, 2)] {
            schema.migrate(&tx, false).await.unwrap();
            let row = tx.query_one("SELECT created_at FROM workspace", &[]).await.unwrap();
            assert_eq!(row.get::<_, i64>(0), id);
        }
        tx.execute("UPDATE moot_schema SET version = 99", &[]).await.unwrap();
        assert_eq!(two.migrate(&tx, false).await, Err(NEWER));
        assert_eq!(server.inspect(&tx).await, Ok(Some(1)));
        tx.execute("UPDATE moot_schema SET identity = 'moot_workspace_1'", &[]).await.unwrap();
        assert_eq!(two.inspect(&tx).await, Err(WRONG));
        tx.rollback().await.unwrap();
        let tx = client.transaction().await.unwrap();
        for schema in [server, one, two] {
            assert_eq!(schema.inspect(&tx).await, Ok(None));
        }
    }
}
