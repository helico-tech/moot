//! The server's database: which workspaces there are, and who is in which. Of the second the workspace itself has the last word.

use std::collections::BTreeSet;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use moot_api::{ApiError, ErrorCode, MyWorkspace, ServerWorkspace, Time};

use super::accounts::SESSION;
use super::{Actor, OptionalExtension, Out, QueryResult, Result, Row, Transaction, Uid, bind::params};
#[cfg(not(target_arch = "wasm32"))]
use super::{look_into, version};

/// How long a deleted workspace can be restored, in milliseconds.
pub(super) const KEPT: i64 = 14 * 86_400_000;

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
    /// Its folder is still there, or was: nobody opens it.
    pub is_deleted: bool,
}

const PLACES: &str = "SELECT id, address, name, ready, deleted_at IS NOT NULL FROM workspaces ORDER BY id";
/// The same in a database from before `0003_deleted.sql`.
#[cfg(not(target_arch = "wasm32"))]
const OLD_PLACES: &str = "SELECT id, address, name, ready, 0 FROM workspaces ORDER BY id";

fn place(r: &Row) -> QueryResult<Place> {
    Ok(Place { id: r.get(0)?, address: r.get(1)?, name: r.get(2)?, ready: r.get(3)?, is_deleted: r.get(4)? })
}

pub fn workspaces(tx: &Transaction) -> Result<Vec<Place>> {
    Ok(tx.prepare_cached(PLACES)?.query_map([], place)?.collect::<QueryResult<_>>()?)
}

/// The same from a file that nothing has opened yet, and that stays as it is. `None` when it is no server's database: it has no
/// tables.
#[cfg(not(target_arch = "wasm32"))]
pub fn workspaces_in(file: &Path) -> Result<Option<Vec<Place>>> {
    let conn = look_into(file)?;
    let places = match version(&conn)? {
        ..1 => return Ok(None),
        1..3 => OLD_PLACES,
        _ => PLACES,
    };
    let mut all = conn.prepare(places)?;
    Ok(Some(all.query_map([], |r| place(&Row::Sqlite(r)))?.collect::<QueryResult<_>>()?))
}

/// Those that are whole, with how many people are in each, and those that were deleted and are not gone.
/// A deleted workspace goes after `?1` milliseconds, but not before `?2`. An open one has no such time.
const WORKSPACES: &str = "SELECT w.id, w.address, w.name, w.created_at,
        (SELECT count(*) FROM memberships WHERE workspace_id = w.id),
        w.deleted_at, CASE WHEN w.deleted_at + ?1 < ?2 THEN ?2 ELSE w.deleted_at + ?1 END,
        (SELECT handle FROM accounts WHERE id = w.deleted_by)
    FROM workspaces w WHERE w.ready";

fn server_workspace(r: &Row) -> QueryResult<ServerWorkspace> {
    let time = |at: usize| r.get::<_, Option<i64>>(at).map(|value| value.map(Time));
    Ok(ServerWorkspace {
        id: r.get(0)?,
        address: r.get(1)?,
        name: r.get(2)?,
        created_at: Time(r.get(3)?),
        people_count: r.get(4)?,
        deleted_at: time(5)?,
        gone_at: time(6)?,
        deleted_by_handle: r.get(7)?,
    })
}

/// All of them. `soonest`: before that no deleted one goes, whatever the time says.
pub fn all_workspaces(tx: &Transaction, soonest: Time) -> Result<Vec<ServerWorkspace>> {
    let mut all = tx.prepare_cached(WORKSPACES)?;
    Ok(all.query_map([KEPT, soonest.0], server_workspace)?.collect::<QueryResult<_>>()?)
}

/// The one with this address, deleted or not.
pub fn workspace_at(tx: &Transaction, address: &str, soonest: Time) -> Result<Option<ServerWorkspace>> {
    let sql = format!("{WORKSPACES} AND w.address = ?3");
    let mut one = tx.prepare_cached(&sql)?;
    Ok(one.query_row(params![KEPT, soonest.0, address], server_workspace).optional()?)
}

/// The deleted ones, those that go first in front.
pub fn deleted_workspaces(tx: &Transaction, soonest: Time) -> Result<Vec<ServerWorkspace>> {
    let sql = format!("{WORKSPACES} AND w.deleted_at IS NOT NULL ORDER BY w.deleted_at");
    let mut all = tx.prepare_cached(&sql)?;
    Ok(all.query_map([KEPT, soonest.0], server_workspace)?.collect::<QueryResult<_>>()?)
}

/// The deleted ones that an account was in. Nobody looks into one, so there is nothing new in it.
pub fn deleted_workspaces_of(tx: &Transaction, account_id: i64, soonest: Time) -> Result<Vec<MyWorkspace>> {
    let sql = format!(
        "{WORKSPACES} AND w.deleted_at IS NOT NULL
         AND EXISTS (SELECT 1 FROM memberships m WHERE m.workspace_id = w.id AND m.account_id = ?3)"
    );
    let mut all = tx.prepare_cached(&sql)?;
    let all = all.query_map([KEPT, soonest.0, account_id], server_workspace)?;
    let mine = |one: QueryResult<ServerWorkspace>| {
        let ServerWorkspace { id, address, name, deleted_at, gone_at, deleted_by_handle, .. } = one?;
        let (role, unread, mention_count) = (None, false, 0);
        Ok(MyWorkspace { id, address, name, role, unread, mention_count, deleted_at, gone_at, deleted_by_handle })
    };
    all.map(mine).collect()
}

/// How many are open, or are being made.
pub fn open_workspaces(tx: &Transaction) -> Result<u32> {
    let sql = "SELECT count(*) FROM workspaces WHERE deleted_at IS NULL";
    Ok(tx.prepare_cached(sql)?.query_row([], |r| r.get(0))?)
}

/// From here on it is there for nobody. Who was in it stays written down, so that they can be told.
pub fn delete_workspace(tx: &Transaction, id: i64, by: i64, now: Time) -> Result<()> {
    let sql = "UPDATE workspaces SET deleted_at = ?3, deleted_by = ?2 WHERE id = ?1";
    tx.execute(sql, params![id, by, now.0])?;
    Ok(())
}

/// And from here on it is there again.
pub fn restore_workspace(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("UPDATE workspaces SET deleted_at = NULL, deleted_by = NULL WHERE id = ?1", [id])?;
    Ok(())
}

/// The end of a deleted one, whose folder is gone: its address is free.
pub fn remove_deleted(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM memberships WHERE workspace_id = ?1", [id])?;
    tx.execute("DELETE FROM workspaces WHERE id = ?1 AND deleted_at IS NOT NULL", [id])?;
    Ok(())
}

/// Holds an address for a workspace that is being made. Its id is above every one that ever was, and above `above`.
pub fn add_workspace(
    tx: &Transaction,
    above: i64,
    address: &str,
    name: &str,
    now: Time,
    actor: Option<Actor>,
) -> Result<i64> {
    let mut there = tx.prepare_cached("SELECT deleted_at IS NOT NULL FROM workspaces WHERE address = ?1")?;
    if let Some(is_deleted) = there.query_row([address], |r| r.get(0)).optional()? {
        let text = match is_deleted {
            true => "A workspace that was deleted still has this address. Restore it, or pick another one.",
            false => "There is already a workspace at this address.",
        };
        return Err(ApiError::new(ErrorCode::Conflict, text).at("address").into());
    }
    let sql = if tx.is_postgres() {
        "WITH next_id AS (
           UPDATE workspace_ids SET last_id = greatest(last_id, ?1) + 1 WHERE singleton = 1 RETURNING last_id
         )
         INSERT INTO workspaces (id, address, name, created_at, making_by, making_token)
         SELECT last_id, ?2, ?3, ?4, ?5, ?6 FROM next_id RETURNING id"
    } else {
        "INSERT INTO workspaces (id, address, name, created_at, making_by, making_token) VALUES (
           1 + max(?1, ifnull((SELECT seq FROM sqlite_sequence WHERE name = 'workspaces'), 0)), ?2, ?3, ?4, ?5, ?6)
         RETURNING id"
    };
    Ok(tx.query_row(
        sql,
        params![above, address, name, now.0, actor.map(|a| a.by), actor.and_then(|a| a.token)],
        |r| r.get(0),
    )?)
}

/// It is whole: from here on it is there.
pub fn make_ready(tx: &Transaction, out: &mut Out, id: i64) -> Result<()> {
    // Also at the next start after a crash. Setup, the demo and old databases have no such caller.
    let (by, token): (Option<i64>, Option<i64>) =
        tx.query_row("SELECT making_by, making_token FROM workspaces WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if let Some(by) = by {
        let actor =
            Actor { op: "workspace.create", by, token, asked_by: None, server: true, noting: moot_api::Noting::Always };
        out.note(actor.on("workspace", id));
    }
    tx.execute("UPDATE workspaces SET ready = TRUE, making_by = NULL, making_token = NULL WHERE id = ?1", [id])?;
    Ok(())
}

/// Lets go of the address of one that was never ready. Says whether it did.
pub fn remove_unready(tx: &Transaction, id: i64) -> Result<bool> {
    Ok(tx.execute("DELETE FROM workspaces WHERE id = ?1 AND NOT ready", [id])? > 0)
}

pub fn call_workspace(tx: &Transaction, id: i64, name: &str) -> Result<()> {
    tx.execute("UPDATE workspaces SET name = ?2 WHERE id = ?1 AND name <> ?2", params![id, name])?;
    Ok(())
}

pub fn add_membership(tx: &Transaction, account_id: i64, workspace_id: i64) -> Result<()> {
    let sql = "INSERT INTO memberships (account_id, workspace_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING";
    tx.execute(sql, [account_id, workspace_id])?;
    Ok(())
}

/// The same for whom the workspace knows, or the other way round. Nothing for an account that is not there.
pub fn set_membership(tx: &Transaction, uid: &Uid, workspace_id: i64, is_in: bool) -> Result<()> {
    let sql = if is_in {
        "INSERT INTO memberships (account_id, workspace_id) SELECT id, ?2 FROM accounts WHERE uid = ?1
         ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM memberships WHERE account_id = (SELECT id FROM accounts WHERE uid = ?1) AND workspace_id = ?2"
    };
    tx.execute(sql, params![uid, workspace_id])?;
    Ok(())
}

/// These accounts are in it, and no other. Gives only what changed: the account and whether it is in now.
pub fn set_memberships(tx: &Transaction, workspace_id: i64, accounts: &[Uid]) -> Result<Vec<(i64, bool)>> {
    let mut remove = tx.prepare_cached("DELETE FROM memberships WHERE workspace_id = ?1 RETURNING account_id")?;
    let mut before = remove.query_map([workspace_id], |r| r.get(0))?.collect::<QueryResult<BTreeSet<i64>>>()?;
    let sql = "INSERT INTO memberships (account_id, workspace_id) SELECT id, ?2 FROM accounts WHERE uid = ?1
               RETURNING account_id";
    let mut add = tx.prepare_cached(sql)?;
    let mut changes = Vec::new();
    for uid in accounts {
        let account = add.query_row(params![uid, workspace_id], |r| r.get(0)).optional()?;
        if let Some(id) = account
            && !before.remove(&id)
        {
            changes.push((id, true));
        }
    }
    changes.extend(before.into_iter().map(|id| (id, false)));
    Ok(changes)
}

/// Those that an account is in, for all that the server knows. The deleted ones too.
pub fn workspaces_of(tx: &Transaction, account_id: i64) -> Result<Vec<i64>> {
    let mut all = tx.prepare_cached("SELECT workspace_id FROM memberships WHERE account_id = ?1")?;
    Ok(all.query_map([account_id], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// The addresses of those that are open, by name.
pub(super) fn addresses_of(tx: &Transaction, account_id: i64) -> Result<Vec<String>> {
    // A restore is not visible until the workspace acknowledges its generation.
    let opened = if cfg!(target_arch = "wasm32") { "AND NOT w.opening AND NOT w.purging" } else { "" };
    let sql = format!(
        "SELECT w.address FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
               WHERE m.account_id = ?1 AND w.ready AND w.deleted_at IS NULL {opened} ORDER BY w.address"
    );
    let mut all = tx.prepare_cached(&sql)?;
    Ok(all.query_map([account_id], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// How many workspaces that are open the person of this session is in. `None`: it has ended.
pub fn workspaces_of_session(tx: &Transaction, session: i64, now: Time) -> Result<Option<u32>> {
    let sql = "SELECT (SELECT count(*) FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
                       WHERE m.account_id = s.account_id AND w.deleted_at IS NULL)
               FROM sessions s WHERE s.id = ?1 AND s.last_used_at > ?2";
    Ok(tx.prepare_cached(sql)?.query_row([session, now.0 - SESSION], |r| r.get(0)).optional()?)
}
