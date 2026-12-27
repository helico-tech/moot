//! The server's database: which workspaces there are, and who is in which. Of the second the workspace itself has the last word.

use std::path::Path;

use moot_api::{ApiError, ErrorCode, ServerWorkspace, Time};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::accounts::SESSION;
use super::{Result, Uid, look_into, version};

/// Where a workspace is.
#[derive(Debug, Clone)]
pub struct Place {
    /// Also the name of its folder.
    pub id: i64,
    pub address: String,
    /// A copy of what the workspace says.
    pub name: String,
    /// Not while it is being made.
    pub ready: bool,
}

const PLACES: &str = "SELECT id, address, name, ready FROM workspaces ORDER BY id";

fn place(r: &Row) -> rusqlite::Result<Place> {
    Ok(Place { id: r.get(0)?, address: r.get(1)?, name: r.get(2)?, ready: r.get(3)? })
}

pub fn workspaces(tx: &Transaction) -> Result<Vec<Place>> {
    Ok(tx.prepare_cached(PLACES)?.query_map([], place)?.collect::<rusqlite::Result<_>>()?)
}

/// The same from a file that nothing has opened yet, and that stays as it is. `None` when it is no server's database: it has no
/// tables.
pub fn workspaces_in(file: &Path) -> Result<Option<Vec<Place>>> {
    let conn = look_into(file)?;
    if version(&conn)? == 0 {
        return Ok(None);
    }
    let mut all = conn.prepare(PLACES)?;
    Ok(Some(all.query_map([], place)?.collect::<rusqlite::Result<_>>()?))
}

/// Those that are whole, with how many people are in each.
pub fn all_workspaces(tx: &Transaction) -> Result<Vec<ServerWorkspace>> {
    let sql = "SELECT id, address, name, created_at, (SELECT count(*) FROM memberships WHERE workspace_id = id)
               FROM workspaces WHERE ready = 1";
    let one = |r: &Row| {
        Ok(ServerWorkspace {
            id: r.get(0)?,
            address: r.get(1)?,
            name: r.get(2)?,
            created_at: Time(r.get(3)?),
            people_count: r.get(4)?,
        })
    };
    Ok(tx.prepare_cached(sql)?.query_map([], one)?.collect::<rusqlite::Result<_>>()?)
}

/// Holds an address for a workspace that is being made. Its id is above every one that ever was, and above `above`.
pub fn add_workspace(tx: &Transaction, above: i64, address: &str, name: &str, now: Time) -> Result<i64> {
    if tx.prepare_cached("SELECT 1 FROM workspaces WHERE address = ?1")?.exists([address])? {
        let text = "There is already a workspace at this address.";
        return Err(ApiError::new(ErrorCode::Conflict, text).at("address").into());
    }
    tx.execute(
        "INSERT INTO workspaces (id, address, name, created_at) VALUES (
           1 + max(?1, ifnull((SELECT seq FROM sqlite_sequence WHERE name = 'workspaces'), 0)), ?2, ?3, ?4)",
        params![above, address, name, now.0],
    )?;
    Ok(tx.last_insert_rowid())
}

/// It is whole: from here on it is there.
pub fn make_ready(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("UPDATE workspaces SET ready = 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// Lets go of the address of one that was never ready. Says whether it did.
pub fn remove_unready(tx: &Transaction, id: i64) -> Result<bool> {
    Ok(tx.execute("DELETE FROM workspaces WHERE id = ?1 AND ready = 0", [id])? > 0)
}

pub fn call_workspace(tx: &Transaction, id: i64, name: &str) -> Result<()> {
    tx.execute("UPDATE workspaces SET name = ?2 WHERE id = ?1 AND name <> ?2", params![id, name])?;
    Ok(())
}

pub fn add_membership(tx: &Transaction, account_id: i64, workspace_id: i64) -> Result<()> {
    let sql = "INSERT OR IGNORE INTO memberships (account_id, workspace_id) VALUES (?1, ?2)";
    tx.execute(sql, [account_id, workspace_id])?;
    Ok(())
}

/// The same for whom the workspace knows, or the other way round. Nothing for an account that is not there.
pub fn set_membership(tx: &Transaction, uid: &Uid, workspace_id: i64, is_in: bool) -> Result<()> {
    let sql = if is_in {
        "INSERT OR IGNORE INTO memberships (account_id, workspace_id) SELECT id, ?2 FROM accounts WHERE uid = ?1"
    } else {
        "DELETE FROM memberships WHERE account_id = (SELECT id FROM accounts WHERE uid = ?1) AND workspace_id = ?2"
    };
    tx.execute(sql, params![uid, workspace_id])?;
    Ok(())
}

/// These accounts are in it, and no other.
pub fn set_memberships(tx: &Transaction, workspace_id: i64, accounts: &[Uid]) -> Result<()> {
    tx.execute("DELETE FROM memberships WHERE workspace_id = ?1", [workspace_id])?;
    let sql = "INSERT INTO memberships (account_id, workspace_id) SELECT id, ?2 FROM accounts WHERE uid = ?1";
    let mut add = tx.prepare_cached(sql)?;
    for uid in accounts {
        add.execute(params![uid, workspace_id])?;
    }
    Ok(())
}

/// Those that an account is in, for all that the server knows.
pub fn workspaces_of(tx: &Transaction, account_id: i64) -> Result<Vec<i64>> {
    let mut all = tx.prepare_cached("SELECT workspace_id FROM memberships WHERE account_id = ?1")?;
    Ok(all.query_map([account_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The addresses of the same, by name.
pub(super) fn addresses_of(tx: &Transaction, account_id: i64) -> Result<Vec<String>> {
    let sql = "SELECT w.address FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
               WHERE m.account_id = ?1 ORDER BY w.address";
    let mut all = tx.prepare_cached(sql)?;
    Ok(all.query_map([account_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// How many workspaces the person of this session is in. `None`: it has ended.
pub fn workspaces_of_session(tx: &Transaction, session: i64, now: Time) -> Result<Option<u32>> {
    let sql = "SELECT (SELECT count(*) FROM memberships m WHERE m.account_id = s.account_id)
               FROM sessions s WHERE s.id = ?1 AND s.last_used_at > ?2";
    Ok(tx.prepare_cached(sql)?.query_row([session, now.0 - SESSION], |r| r.get(0)).optional()?)
}
