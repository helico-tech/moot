//! The native server owns its upload store and checks each workspace namespace.
use super::{OptionalExtension, Result, Transaction};
use crate::store;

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
    let conn = store::look_into(path)?;
    if store::version(&conn)? < 12 && expected.is_none() {
        return Ok(()); // Before 0012_uploads.sql all uploads were local.
    }
    check_namespace(&Transaction::Sqlite(&conn), expected)
}

pub(crate) fn check_namespace(tx: &Transaction, expected: Option<&str>) -> Result<()> {
    let prefix: Option<String> = tx.query_row("SELECT prefix FROM upload_namespace", [], |r| r.get(0)).optional()?;
    if prefix.as_deref() != expected || (expected.is_none() && tx.prepare("SELECT 1 FROM upload_objects")?.exists([])?)
    {
        return Err(store::Error::Start("This workspace belongs to a different upload store.".into()));
    }
    Ok(())
}
