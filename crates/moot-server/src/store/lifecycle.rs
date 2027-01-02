//! Durable handoff between the two SQLite owners. Every function runs on just one side.
use moot_api::{ServerWorkspace, Time};
use serde::{Deserialize, Serialize};

use super::{
    self as store, Actor, Error, OptionalExtension, Out, QueryResult, Result, Row, Transaction, Uid, bind::params,
};
use crate::{
    directory,
    identity::{self, SignedIn},
    membership::{self, Person},
    secrets,
};

/// The numeric id selects the object. The random stamp prevents a restored directory from
/// adopting an unrelated object or its files. The generation changes at delete and restore.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub id: i64,
    pub address: String,
    pub stamp: String,
    pub generation: i64,
}

impl Key {
    /// A single empty lookup object, never one per unknown address. Zero is not an allocated id.
    pub fn nowhere() -> Self {
        Self { id: 0, address: String::new(), stamp: String::new(), generation: 0 }
    }
}

pub struct Entry {
    pub key: Key,
    pub name: String,
    pub ready: bool,
    pub deleted: Option<Time>,
    pub purging: bool,
    pub dirty: bool,
    pub files_gone: bool,
}

impl Entry {
    pub fn active(&self) -> bool {
        self.ready && self.deleted.is_none() && !self.purging
    }
}

const ENTRIES: &str =
    "SELECT id, address, incarnation, generation, name, ready, deleted_at, purging, dirty, files_gone FROM workspaces";
fn entry(row: &Row) -> QueryResult<Entry> {
    Ok(Entry {
        key: Key { id: row.get(0)?, address: row.get(1)?, stamp: row.get(2)?, generation: row.get(3)? },
        name: row.get(4)?,
        ready: row.get(5)?,
        deleted: row.get::<_, Option<i64>>(6)?.map(Time),
        purging: row.get(7)?,
        dirty: row.get(8)?,
        files_gone: row.get(9)?,
    })
}

pub fn route(tx: &Transaction, address: &str) -> Result<Option<Key>> {
    let sql = format!("{ENTRIES} WHERE address = ?1 AND ready AND deleted_at IS NULL AND NOT opening AND NOT purging");
    Ok(tx.query_row(&sql, [address], entry).optional()?.map(|one| one.key))
}

/// A matching creation or restore may finish publication without another Workspace
/// call. Only a missing, closed or replaced owner is a definitive refusal.
pub fn delivery_active(tx: &Transaction, key: &Key) -> Result<Option<bool>> {
    let sql = "SELECT ready AND NOT opening FROM workspaces WHERE id = ?1 AND address = ?2
               AND incarnation = ?3 AND generation = ?4 AND deleted_at IS NULL AND NOT purging";
    let owner = params![key.id, key.address, key.stamp, key.generation];
    Ok(match tx.query_row(sql, owner, |r| r.get(0)).optional()? {
        None => Some(false),
        Some(false) => None,
        Some(true) => Some(true),
    })
}

/// Only open workspaces have live receivers. Reject a partial census.
pub fn push_keys(tx: &Transaction) -> Result<Vec<Key>> {
    let most = crate::directory::MOST;
    let sql = format!("{ENTRIES} WHERE ready AND NOT opening AND NOT purging AND deleted_at IS NULL LIMIT ?1");
    let keys =
        tx.prepare_cached(&sql)?.query_map([most + 1], |row| Ok(entry(row)?.key))?.collect::<QueryResult<Vec<_>>>()?;
    if keys.len() > most as usize {
        return Err(Error::Value);
    }
    Ok(keys)
}

/// Health and live warning checks never consult retained workspaces.
pub fn open_check_keys(tx: &Transaction) -> Result<Vec<Key>> {
    let rows = check_rows(tx, false)?;
    checked(rows)
}

/// Include a complete retained census when it fits, otherwise report only open workspaces.
/// Separate allowances keep retained rows from crowding the open workspaces out of the report.
pub fn check_keys(tx: &Transaction) -> Result<Vec<(Key, bool)>> {
    let mut keys: Vec<_> = open_check_keys(tx)?.into_iter().map(|key| (key, false)).collect();
    let retained = check_rows(tx, true)?;
    if retained.len() <= directory::MOST as usize {
        keys.extend(checked(retained)?.into_iter().map(|key| (key, true)));
        keys.sort_unstable_by_key(|(key, _)| key.id);
    }
    Ok(keys)
}

fn check_rows(tx: &Transaction, closed: bool) -> Result<Vec<(Key, bool)>> {
    let sql = if closed {
        "SELECT id, address, incarnation, generation, ready AND NOT opening AND NOT purging AND NOT dirty
         FROM workspaces WHERE deleted_at IS NOT NULL ORDER BY id LIMIT ?1"
    } else {
        "SELECT id, address, incarnation, generation, ready AND NOT opening AND NOT purging
         FROM workspaces WHERE deleted_at IS NULL ORDER BY id LIMIT ?1"
    };
    let rows = tx
        .prepare_cached(sql)?
        .query_map([directory::MOST + 1], |row| {
            Ok((
                Key { id: row.get(0)?, address: row.get(1)?, stamp: row.get(2)?, generation: row.get(3)? },
                row.get(4)?,
            ))
        })?
        .collect::<QueryResult<Vec<_>>>()?;
    Ok(rows)
}

fn checked(rows: Vec<(Key, bool)>) -> Result<Vec<Key>> {
    if rows.len() > directory::MOST as usize || rows.iter().any(|(key, ready)| key.id <= 0 || !ready) {
        return Err(Error::Value);
    }
    Ok(rows.into_iter().map(|(key, _)| key).collect())
}

pub fn check_current(tx: &Transaction, key: &Key, closed: bool) -> Result<()> {
    let sql = "SELECT 1 FROM workspaces WHERE id = ?1 AND address = ?2 AND incarnation = ?3 AND generation = ?4
               AND (deleted_at IS NOT NULL) = ?5 AND ready AND NOT opening AND NOT purging
               AND (deleted_at IS NULL OR NOT dirty)";
    if !tx.prepare_cached(sql)?.exists(params![key.id, key.address, key.stamp, key.generation, closed])? {
        return Err(Error::Value);
    }
    Ok(())
}

/// Commit local cleanup before any remote call, even if a workspace never answers.
pub fn cleanup(tx: &Transaction, now: Time) -> Result<Option<Time>> {
    const BATCH: i64 = 64;
    let correction = store::worker_limits::remove_expired(tx, now, BATCH)?;
    store::actions::remove_old_actions(tx, now, BATCH)?;
    Ok(correction)
}

/// Start after the saved cursor and wrap around once.
pub fn repair_batch(tx: &Transaction, now: Time, floor: Time) -> Result<Vec<Entry>> {
    let sql = format!(
        "{ENTRIES} WHERE NOT ready OR dirty OR purging OR (deleted_at <= ?1 AND ?2)
        ORDER BY id <= (SELECT after_id FROM cleanup_clock WHERE id = 1), id LIMIT 4"
    );
    let due = params![now.0 - super::workspaces::KEPT, now.0 >= floor.0];
    Ok(tx.prepare_cached(&sql)?.query_map(due, entry)?.collect::<QueryResult<Vec<_>>>()?)
}

/// Save the cursor before each remote call. Even a timeout on the first object cannot starve the rest.
pub fn attempting(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("UPDATE cleanup_clock SET after_id = ?1 WHERE id = 1", [id])?;
    Ok(())
}

/// Continue a backlog soon; otherwise wake hourly only while retaining deleted workspaces.
pub fn next_wake(tx: &Transaction, now: Time, floor: Option<Time>) -> Result<Option<Time>> {
    let sql = "SELECT 1 FROM workspaces WHERE NOT ready OR dirty OR purging OR (deleted_at <= ?1 AND ?2) LIMIT 1";
    // Only an alarm can confirm the grace period. A request preserves any earlier wakeup.
    let past_grace = floor.is_some_and(|at| now >= at);
    if tx.prepare_cached(sql)?.exists(params![now.0 - super::workspaces::KEPT, past_grace])? {
        return Ok(Some(Time(now.0 + 60_000)));
    }
    let retained = tx.prepare_cached("SELECT 1 FROM workspaces WHERE deleted_at IS NOT NULL LIMIT 1")?.exists([])?;
    Ok(retained.then_some(Time(now.0 + identity::HOUR)))
}

/// Each local contributor keeps its own deadline even when a remote repair is pending.
pub fn next_cleanup(tx: &Transaction, now: Time) -> Result<Option<Time>> {
    let soon = Time(now.0 + 60_000);
    // Don't spin on an overdue batch or push a nearer deadline out to the next retry.
    let limits = store::worker_limits::next_expiries(tx)?;
    let next = limits.into_iter().chain([store::actions::next_expiry(tx)?]);
    Ok(next.flatten().map(|at| if at <= now { soon } else { at }).min())
}

pub fn by_id(tx: &Transaction, id: i64) -> Result<Entry> {
    tx.query_row(&format!("{ENTRIES} WHERE id = ?1"), [id], entry)
        .optional()?
        .ok_or_else(|| identity::no_workspace().into())
}

pub fn current(tx: &Transaction, key: &Key) -> Result<Entry> {
    let one = by_id(tx, key.id)?;
    if one.key != *key {
        return Err(identity::no_workspace().into());
    }
    Ok(one)
}

pub fn reserve(
    tx: &Transaction,
    owner: i64,
    name: &str,
    address: &str,
    now: Time,
    actor: Option<Actor>,
) -> Result<Entry> {
    directory::room(tx)?;
    let id = store::add_workspace(tx, 0, address, name, now, actor)?;
    let stamp = secrets::secret()?;
    tx.execute("UPDATE workspaces SET first_owner = ?1, incarnation = ?2 WHERE id = ?3", params![owner, stamp, id])?;
    current(tx, &Key { id, address: address.to_owned(), stamp, generation: 0 })
}

pub fn owner(tx: &Transaction, key: &Key) -> Result<Person> {
    let sql = "SELECT a.id, a.uid FROM workspaces w JOIN accounts a ON a.id = w.first_owner
               WHERE w.id = ?1 AND w.incarnation = ?2 AND NOT w.ready";
    let (id, uid) = tx.query_row(sql, params![key.id, key.stamp], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(Person::of(&store::account(tx, id)?, uid))
}

/// Copy the current members, not an old grant to the original owner. After a restore these may differ.
#[derive(Serialize, Deserialize)]
pub struct Projection {
    pub name: String,
    pub active: Vec<Uid>,
}

pub fn project(tx: &Transaction, out: &mut Out, key: &Key, projection: &Projection) -> Result<()> {
    let one = current(tx, key)?;
    if one.deleted.is_some() || one.purging {
        return Err(identity::no_workspace().into());
    }
    if !one.ready {
        store::make_ready(tx, out, key.id)?;
        tx.execute("UPDATE workspaces SET first_owner = NULL WHERE id = ?1", [key.id])?;
    }
    copy_memberships(tx, key, projection)
}

/// The directory also needs the last confirmed membership when a workspace closes.
pub fn copy_memberships(tx: &Transaction, key: &Key, projection: &Projection) -> Result<()> {
    store::set_memberships(tx, key.id, &projection.active)?;
    store::call_workspace(tx, key.id, &projection.name)?;
    mark(tx, key, false)
}

/// Persist before the remote write. Its reply may never arrive.
pub fn mark(tx: &Transaction, key: &Key, dirty: bool) -> Result<()> {
    let sql = "UPDATE workspaces SET dirty = ?1, opening = 0 WHERE id = ?2 AND incarnation = ?3 AND generation = ?4";
    if tx.execute(sql, params![dirty, key.id, key.stamp, key.generation])? != 1 {
        return Err(Error::WrongSchema);
    }
    Ok(())
}

pub fn transition(tx: &Transaction, id: i64) -> Result<Key> {
    let sql = "UPDATE workspaces SET generation = generation + 1, dirty = 1, opening = (deleted_at IS NULL)
               WHERE id = ?1 AND ready AND NOT purging
               RETURNING id, address, incarnation, generation, name, ready, deleted_at, purging, dirty, files_gone";
    Ok(tx.query_row(sql, [id], entry)?.key)
}

pub fn restore(
    tx: &Transaction,
    out: &mut Out,
    key: &Key,
    me: &SignedIn,
    actor: Actor,
    now: Time,
    projection: &Projection,
) -> Result<(ServerWorkspace, Key)> {
    directory::still_admin(tx, me, now)?;
    let one = current(tx, key)?;
    if !one.ready || one.purging || one.deleted.is_none() {
        return Err(identity::no_workspace().into());
    }
    directory::room(tx)?;
    store::restore_workspace(tx, key.id)?;
    project(tx, out, key, projection)?;
    out.note(actor.on("workspace", key.id));
    Ok((directory::there(tx, &key.address, now)?, transition(tx, key.id)?))
}

/// Keep the same grace through ordinary eviction. An overdue hourly heartbeat after downtime or
/// a clock discontinuity starts a fresh day of grace. No heartbeat is needed without deleted data.
pub fn heartbeat(tx: &Transaction, now: Time) -> Result<Time> {
    let floor = grace(tx, now)?;
    tx.execute("INSERT INTO cleanup_clock (id, seen, soonest) VALUES (1, ?1, ?2) ON CONFLICT(id) DO UPDATE SET seen = excluded.seen, soonest = excluded.soonest", [now.0, floor.0])?;
    Ok(floor)
}

/// What a heartbeat would keep. Enough to show when a deleted workspace goes, never to remove it.
pub fn grace(tx: &Transaction, now: Time) -> Result<Time> {
    let sql = "SELECT seen, soonest FROM cleanup_clock WHERE id = 1";
    let old: Option<(i64, i64)> = tx.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(Time(match old {
        Some((seen, floor)) if (0..=2 * identity::HOUR).contains(&(now.0 - seen)) => floor,
        _ => now.0 + 24 * identity::HOUR,
    }))
}

pub fn begin_purge(tx: &Transaction, key: &Key, now: Time, floor: Time) -> Result<bool> {
    let one = current(tx, key)?;
    if one.purging {
        return Ok(true);
    }
    if !one.ready || one.deleted.is_none() || one.dirty {
        return Ok(false);
    }
    let gone = directory::there(tx, &key.address, floor)?.gone_at;
    if !gone.is_some_and(|at| at.0 <= now.0) {
        return Ok(false);
    }
    tx.execute("UPDATE workspaces SET purging = 1 WHERE id = ?1", [key.id])?;
    Ok(true)
}

/// Only after a matching sealed object has confirmed the last page of file deletions may a
/// retry treat an absent database as a lost successful deleteAll reply.
pub fn files_removed(tx: &Transaction, key: &Key) -> Result<()> {
    let one = current(tx, key)?;
    if !one.purging || one.deleted.is_none() {
        return Err(Error::WrongSchema);
    }
    tx.execute("UPDATE workspaces SET files_gone = 1 WHERE id = ?1", [key.id])?;
    Ok(())
}

pub fn finish_purge(tx: &Transaction, key: &Key) -> Result<()> {
    let one = current(tx, key)?;
    if !one.purging || !one.files_gone || one.deleted.is_none() {
        return Err(Error::WrongSchema);
    }
    // A final purge need not wait for the session deadlines of former members.
    tx.execute("UPDATE push_cleanup SET due = 0, retry = 0 WHERE workspace = ?1", [key.id])?;
    store::remove_deleted(tx, key.id)
}

// Workspace database only below this line.

/// A user may return with the same id and server session, but not the same membership.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub user: i64,
    epoch: i64,
}

pub fn active_membership(tx: &Transaction, user: i64) -> Result<Membership> {
    let sql = "SELECT membership_epoch FROM users WHERE id = ?1 AND deactivated_at IS NULL";
    let epoch = tx.query_row(sql, [user], |r| r.get(0)).optional()?.ok_or_else(identity::no_workspace)?;
    Ok(Membership { user, epoch })
}

/// Alarms have no request carrying a key. Never open a closed or uninitialized workspace for one.
pub fn active_key(tx: &Transaction) -> Result<Option<Key>> {
    let sql = "SELECT server_id, address, incarnation, generation FROM workspace
               WHERE server_id > 0 AND incarnation IS NOT NULL AND general_id IS NOT NULL AND NOT closed AND NOT purging";
    Ok(tx
        .query_row(sql, [], |r| Ok(Key { id: r.get(0)?, address: r.get(1)?, stamp: r.get(2)?, generation: r.get(3)? }))
        .optional()?)
}

/// An empty schema is not proof of successful creation. A partially matching stamp is never empty.
pub fn probe(tx: &Transaction, key: &Key) -> Result<bool> {
    let sql = "SELECT server_id, address, incarnation, general_id FROM workspace WHERE id = 1";
    let (id, address, stamp, general): (Option<i64>, Option<String>, Option<String>, Option<i64>) =
        tx.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    if id.is_none() && address.is_none() && stamp.is_none() && general.is_none() {
        return Ok(false);
    }
    if id != Some(key.id)
        || address.as_ref() != Some(&key.address)
        || stamp.as_ref() != Some(&key.stamp)
        || general.is_none()
    {
        return Err(Error::WrongSchema);
    }
    Ok(true)
}

pub fn initialize(tx: &Transaction, out: &mut Out, key: &Key, owner: &Person, name: &str, now: Time) -> Result<()> {
    if probe(tx, key)? {
        return Ok(());
    }
    if key.generation != 0 {
        return Err(Error::WrongSchema);
    }
    store::set_place(tx, key.id, &key.address)?;
    tx.execute("UPDATE workspace SET incarnation = ?1", [&key.stamp])?;
    membership::first_things(tx, out, owner, name, now)
}

/// Refuse restoration from an older directory once removal of this object's files has begun.
pub fn seal(tx: &Transaction, key: &Key) -> Result<()> {
    let sql = "UPDATE workspace SET purging = 1 WHERE server_id = ?1 AND address = ?2 AND incarnation = ?3 AND generation = ?4 AND closed";
    if tx.execute(sql, params![key.id, key.address, key.stamp, key.generation])? != 1 {
        return Err(Error::WrongSchema);
    }
    Ok(())
}

/// Server holds its turn during handoff, so its session cannot be revoked but the clock can advance.
pub fn session_active(used_at: Option<Time>, now: Time) -> Result<()> {
    if used_at.is_some_and(|at| at.0 > now.0 - super::accounts::SESSION) {
        Ok(())
    } else {
        Err(identity::sign_in_first().into())
    }
}

pub fn gate(tx: &Transaction, key: &Key, closed: bool) -> Result<()> {
    let sql = "SELECT 1 FROM workspace WHERE server_id = ?1 AND address = ?2 AND incarnation = ?3 AND generation = ?4 AND closed = ?5 AND NOT purging";
    if !tx.prepare_cached(sql)?.exists(params![key.id, key.address, key.stamp, key.generation, closed])? {
        return Err(identity::no_workspace().into());
    }
    Ok(())
}

pub fn advance(tx: &Transaction, key: &Key, closed: bool) -> Result<()> {
    let sql = "UPDATE workspace SET generation = ?1, closed = ?2 WHERE server_id = ?3 AND address = ?4 AND incarnation = ?5 AND generation < ?1 AND NOT purging";
    tx.execute(sql, params![key.generation, closed, key.id, key.address, key.stamp])?;
    gate(tx, key, closed)
}

pub fn projection(tx: &Transaction) -> Result<Projection> {
    let active = store::people(tx)?.into_iter().filter_map(|(uid, _, active)| active.then_some(uid)).collect();
    Ok(Projection { name: store::workspace(tx)?.name, active })
}
