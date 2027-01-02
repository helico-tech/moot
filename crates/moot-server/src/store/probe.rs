//! A write on the same connection as real writes: SQLite's page limit belongs to the connection.

use std::io;
use std::sync::Arc;

use super::{Result, Store, Transaction};

/// These still take up room, but their databases must stay closed.
pub(crate) fn deleted(tx: &Transaction) -> Result<Vec<i64>> {
    let mut ids = tx.prepare_cached("SELECT id FROM workspaces WHERE ready AND deleted_at IS NOT NULL")?;
    Ok(ids.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

pub(crate) async fn write(store: &Arc<Store>) -> Result<()> {
    store
        .note(|tx, _| {
            let Transaction::Sqlite(conn) = tx else {
                tx.execute("UPDATE moot_schema SET version = version WHERE singleton", [])?;
                return Ok(());
            };
            let number = |sql| tx.query_row(sql, [], |row| row.get::<_, i64>(0));
            // Writing page one alone can still work when SQLite cannot grow the database.
            if number("PRAGMA page_count")? >= number("PRAGMA max_page_count")? {
                return Err(io::Error::from(io::ErrorKind::StorageFull).into());
            }
            // A real WAL frame, but no row, sequence or event. Reading and writing the same value inside
            // BEGIN IMMEDIATE means we cannot overwrite a change made by somebody else.
            conn.pragma_update(None, "user_version", number("PRAGMA user_version")?)?;
            Ok(())
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clock;
    use crate::store::{Kind, lock, newest_seq};

    #[tokio::test]
    async fn writes_a_page_without_changing_the_version_or_sending_an_event() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("moot.db"), Kind::Workspace, Clock::default()).unwrap();
        let mut events = store.subscribe();
        let versions = || {
            store.read(|tx| {
                let get = |sql| tx.query_row(sql, [], |row| row.get::<_, i64>(0));
                Ok((get("PRAGMA user_version")?, get("PRAGMA schema_version")?, newest_seq(tx)?))
            })
        };
        let before = versions().await.unwrap();
        let wal = || dir.path().join("moot.db-wal").metadata().unwrap().len();
        let size = wal();
        write(&store).await.unwrap();
        assert!(wal() > size);
        assert_eq!(versions().await.unwrap(), before);
        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_unwritable_database_is_in_both_reports_until_it_recovers() {
        let _turn = crate::log::disk::TURN.lock().await;
        let home = tempfile::tempdir().unwrap();
        let server = crate::Server::open(home.path(), crate::Settings::default()).await.unwrap();
        // Start with a successful probe, clearing any previous process-wide full-disk signal.
        server.check_health().await;
        for (sql, broken) in [("PRAGMA query_only=ON", true), ("PRAGMA query_only=OFF", false)] {
            lock(&server.accounts.writer).conn.sqlite().execute_batch(sql).unwrap();
            server.check_health().await;
            assert_eq!(server.health.writable(), !broken);
            let check = crate::health::check(&server).await.unwrap();
            assert_eq!(check.wrong.iter().any(|problem| problem.what == "not_writable"), broken);
            let (_, offline) = crate::state::read(home.path()).unwrap();
            assert_eq!(offline.contains("not_writable"), broken);
        }
    }

    #[tokio::test]
    async fn checks_the_live_writer_and_recovers() {
        let _turn = crate::log::disk::TURN.lock().await;
        let store = Store::in_memory(Kind::Server, Clock::default()).unwrap();
        let set = |sql| lock(&store.writer).conn.sqlite().execute_batch(sql).unwrap();
        set("PRAGMA query_only = ON");
        assert!(!write(&store).await.unwrap_err().is_full());
        set("PRAGMA query_only = OFF; PRAGMA max_page_count = 1");
        assert!(write(&store).await.unwrap_err().is_full());
        set("PRAGMA max_page_count = 1000000");
        write(&store).await.unwrap();
    }
}
