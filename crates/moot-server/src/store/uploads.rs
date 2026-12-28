//! The server remembers its upload store. Each workspace remembers the live remote object for a digest.

use rusqlite::OptionalExtension;

use super::{Result, Transaction};

/// With Postgres, the original disk must be identified even before the first workspace exists.
pub(crate) fn local_identity(tx: &Transaction) -> Result<Option<String>> {
    let sql = "SELECT identity FROM moot_local_uploads WHERE singleton";
    Ok(tx.query_row(sql, [], |r| r.get(0)).optional()?)
}

pub(crate) fn bind_local(tx: &Transaction, identity: &str) -> Result<()> {
    tx.execute("INSERT INTO moot_local_uploads (singleton, identity) VALUES (TRUE, ?1)", [identity])?;
    Ok(())
}

pub(crate) fn binding(tx: &Transaction) -> Result<Option<(String, String, bool)>> {
    let sql = "SELECT location, identity, ready FROM upload_binding";
    Ok(tx.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?)
}

pub(crate) fn bind(tx: &Transaction, location: &str, identity: &str) -> Result<()> {
    let sql = "INSERT INTO upload_binding (id, location, identity) VALUES (1, ?1, ?2)";
    tx.execute(sql, [location, identity])?;
    Ok(())
}

/// Once ready, a missing ownership marker is an error, not an interrupted claim.
pub(crate) fn finish(tx: &Transaction) -> Result<()> {
    tx.query_row("UPDATE upload_binding SET ready = TRUE RETURNING id", [], |_| Ok(()))?;
    Ok(())
}

/// Even a closed workspace can be restored with its files.
pub(crate) fn has_workspaces(tx: &Transaction) -> Result<bool> {
    Ok(tx.prepare("SELECT 1 FROM workspaces")?.exists([])?)
}

pub(crate) fn set_namespace(tx: &Transaction, prefix: &str) -> Result<()> {
    tx.execute("INSERT INTO upload_namespace (id, prefix) VALUES (1, ?1)", [prefix])?;
    Ok(())
}

/// Deleted workspaces are not migrated on startup. A missing database can mean purge already began.
pub(crate) fn check_deleted(path: &std::path::Path, expected: Option<&str>) -> Result<()> {
    if !path.try_exists()? {
        return Ok(());
    }
    let conn = super::look_into(path)?;
    if super::version(&conn)? < 12 && expected.is_none() {
        return Ok(()); // Before 0012_uploads.sql all uploads were local.
    }
    check_namespace(&Transaction::Sqlite(&conn), expected)
}

pub(crate) fn check_namespace(tx: &Transaction, expected: Option<&str>) -> Result<()> {
    let prefix: Option<String> = tx.query_row("SELECT prefix FROM upload_namespace", [], |r| r.get(0)).optional()?;
    if prefix.as_deref() != expected || (expected.is_none() && tx.prepare("SELECT 1 FROM upload_objects")?.exists([])?)
    {
        return Err(super::Error::Start("This workspace belongs to a different upload store.".into()));
    }
    Ok(())
}

pub(crate) fn key(tx: &Transaction, sha: &str) -> Result<Option<String>> {
    let sql = "SELECT object_key FROM upload_objects WHERE sha256 = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([sha], |r| r.get(0)).optional()?)
}

/// For a fresh object only, in the same write as its first file.
pub(crate) fn publish(tx: &Transaction, sha: &str, key: &str) -> Result<()> {
    let sql = "INSERT INTO upload_objects (sha256, object_key) VALUES (?1, ?2)";
    tx.execute(sql, [sha, key])?;
    Ok(())
}

/// Repair missing bytes for every reference, but only if this generation is still current.
pub(crate) fn replace(tx: &Transaction, sha: &str, old: &str, new: &str) -> Result<()> {
    let sql = "UPDATE upload_objects SET object_key = ?3 WHERE sha256 = ?1 AND object_key = ?2 RETURNING sha256";
    tx.query_row(sql, [sha, old, new], |_| Ok(()))?;
    Ok(())
}

/// Only after commit may the caller delete the returned object.
pub(crate) fn retire(tx: &Transaction, sha: &str) -> Result<Option<String>> {
    let sql = "DELETE FROM upload_objects WHERE sha256 = ?1
               AND NOT EXISTS (SELECT 1 FROM files WHERE sha256 = ?1) RETURNING object_key";
    Ok(tx.prepare_cached(sql)?.query_row([sha], |r| r.get(0)).optional()?)
}

/// Under the upload lock, check the exact name from the listing. A later upload of the same bytes has another name.
pub(crate) fn retire_orphan(tx: &Transaction, key: &str) -> Result<bool> {
    let sql = "SELECT sha256 FROM upload_objects WHERE object_key = ?1";
    let sha: Option<String> = tx.prepare_cached(sql)?.query_row([key], |r| r.get(0)).optional()?;
    match sha {
        None => Ok(true),
        Some(sha) => Ok(retire(tx, &sha)?.is_some()),
    }
}

#[cfg(test)]
mod tests {
    use moot_api::{Role, Time};

    use super::*;
    use crate::Clock;
    use crate::store::{self, Kind, NewFile, NewUser, Store};

    #[tokio::test]
    #[ignore = "scripts/test-postgres.sh cargo test -p moot-server --lib -- --ignored store::uploads"]
    async fn postgres_binds_local_uploads_before_the_first_workspace() -> Result<()> {
        use crate::{Server, Settings, uploads::Uploads};
        use std::fs;

        let admin = store::postgres::test_database().connect().await.unwrap();
        admin.batch_execute("CREATE DATABASE moot_uploads_test TEMPLATE template0").await.unwrap();
        let host = std::env::var("PGHOST").unwrap();
        let url = format!("postgresql:///moot_uploads_test?user=postgres&host={host}&sslmode=disable");
        let db = store::Database::parse(&url).unwrap();
        let _lock = db.lock().await.unwrap();
        let original = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let start = |path, uploads| Server::open_postgres(path, Settings::default(), uploads, db.clone(), true);
        let local = Uploads::default;
        let marker = original.path().join("postgres.instance");
        let pending = original.path().join("postgres.instance.new");
        let first = start(original.path(), local()).await?;
        let identity = first.accounts.read(local_identity).await?.unwrap();
        let contents = fs::read_to_string(&marker)?;
        let (database, disk) = contents.split_once('\n').unwrap();
        assert_ne!(database, disk);
        assert_eq!(disk, identity);
        drop(first);
        assert!(start(other.path(), local()).await.is_err());
        assert!(start(other.path(), Uploads::in_memory()).await.is_err());
        assert!(!other.path().join("postgres.instance").exists());
        fs::write(&marker, database)?;
        assert!(start(original.path(), local()).await.is_err());
        fs::write(&marker, format!("{database}\n{}", crate::auth::secret()?))?;
        assert!(start(original.path(), local()).await.is_err());
        fs::remove_file(&marker)?;
        assert!(start(original.path(), local()).await.is_err());
        // A crash after the database commit but before the rename leaves the matching pending marker.
        fs::write(&pending, &contents)?;
        drop(start(original.path(), local()).await?);
        assert!(!pending.exists());
        assert_eq!(fs::read_to_string(&marker)?, contents);
        drop(start(original.path(), local()).await?);
        let client = db.connect().await.unwrap();
        client.batch_execute("DELETE FROM moot_server.moot_local_uploads").await.unwrap();
        assert!(start(original.path(), local()).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn binding_survives_an_interrupted_claim_and_cannot_be_replaced() -> Result<()> {
        let db = Store::in_memory(Kind::Server, Clock::default())?;
        assert_eq!(db.read(binding).await?, None);
        assert!(db.write(|tx, _| finish(tx)).await.is_err());
        db.write(|tx, _| bind(tx, "first", "instance")).await?;
        assert!(db.write(|tx, _| bind(tx, "other", "replacement")).await.is_err());
        assert_eq!(db.read(binding).await?, Some(("first".into(), "instance".into(), false)));
        db.write(|tx, _| finish(tx)).await?;
        assert!(db.write(|tx, _| bind(tx, "first", "instance")).await.is_err());
        assert_eq!(db.read(binding).await?, Some(("first".into(), "instance".into(), true)));
        Ok(())
    }

    #[tokio::test]
    async fn even_unready_and_deleted_workspaces_count() -> Result<()> {
        let db = Store::in_memory(Kind::Server, Clock::default())?;
        db.write(|tx, out| {
            assert!(!has_workspaces(tx)?);
            let id = store::add_workspace(tx, 0, "team", "Team", Time(0), None)?;
            assert!(has_workspaces(tx)?);
            store::make_ready(tx, out, id)?;
            tx.execute("UPDATE workspaces SET deleted_at = 1", [])?;
            assert!(has_workspaces(tx)?);
            Ok(())
        })
        .await
    }

    fn upload(tx: &Transaction, handle: &str) -> Result<i64> {
        store::set_place(tx, 1, "team")?;
        let user = NewUser { account: None, handle, name: handle, role: Role::Member };
        let id = store::add_user(tx, &user, Time(0))?;
        let file = NewFile {
            name: "note.txt".into(),
            kind: "text/plain".into(),
            size: 1,
            sha256: "digest".into(),
            shown: None,
        };
        Ok(store::add_file(tx, id, &file, Time(0))?.id)
    }

    #[tokio::test]
    async fn only_the_last_reference_retires_an_object_and_the_digest_can_be_used_again() -> Result<()> {
        let db = Store::in_memory(Kind::Workspace, Clock::default())?;
        db.write(|tx, _| {
            publish(tx, "digest", "first")?;
            let a = upload(tx, "ada")?;
            let b = upload(tx, "ben")?;
            store::remove_file(tx, a)?;
            assert_eq!(retire(tx, "digest")?, None);
            assert_eq!(key(tx, "digest")?.as_deref(), Some("first"));
            store::remove_file(tx, b)?;
            assert_eq!(retire(tx, "digest")?.as_deref(), Some("first"));
            assert_eq!(key(tx, "digest")?, None);
            Ok(())
        })
        .await?;
        db.write(|tx, _| {
            publish(tx, "digest", "second")?;
            upload(tx, "cam")?;
            assert!(retire_orphan(tx, "first")?);
            assert_eq!(key(tx, "digest")?.as_deref(), Some("second"));
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn after_a_lost_reply_cleanup_follows_committed_references() -> Result<()> {
        let db = Store::in_memory(Kind::Workspace, Clock::default())?;
        let id = db
            .write(|tx, _| {
                publish(tx, "digest", "committed")?;
                upload(tx, "ada")
            })
            .await?;
        db.write(move |tx, _| {
            assert!(!retire_orphan(tx, "committed")?);
            assert!(retire_orphan(tx, "never-published")?);
            assert_eq!(key(tx, "digest")?.as_deref(), Some("committed"));
            store::remove_file(tx, id)
        })
        .await?;
        db.write(|tx, _| {
            assert!(retire_orphan(tx, "committed")?);
            assert_eq!(key(tx, "digest")?, None);
            assert!(retire_orphan(tx, "committed")?);
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn publish_cannot_replace_a_digest_or_share_a_key_between_digests() -> Result<()> {
        let db = Store::in_memory(Kind::Workspace, Clock::default())?;
        db.write(|tx, _| {
            publish(tx, "digest", "first")?;
            upload(tx, "ada")?;
            assert!(publish(tx, "digest", "second").is_err());
            assert!(publish(tx, "other", "first").is_err());
            assert_eq!(key(tx, "digest")?.as_deref(), Some("first"));
            assert_eq!(key(tx, "other")?, None);
            Ok(())
        })
        .await
    }
}
