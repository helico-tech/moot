//! The Server owns the run. A new entry Worker or an evicted isolate cannot start or restore one.
use moot_api::{LogLevels, Time};

use super::{Actor, Error, Kind, OptionalExtension, Result, Store, Transaction, params};
use crate::LogChange;
use crate::identity::SignedIn;
use crate::log::Policy;

pub struct LogRun {
    pub(super) version: [u8; 32],
    pub(super) generation: i64,
    pub started_at: Time,
    active: Option<Temporary>,
}

struct Temporary {
    extra: Policy,
    by: i64,
    expires: Time,
}

impl LogRun {
    pub fn http_context(&self) -> crate::log::HttpContext {
        crate::log::HttpContext {
            version: self.version,
            generation: self.generation,
            workspace: None,
            user: None,
            account: None,
        }
    }

    /// A check released the Server gate to list uploads. Never establish a new run on its return.
    pub fn refresh(&mut self, db: &Store, version: Option<[u8; 32]>, now: Time) -> Result<()> {
        if version != Some(self.version) {
            return Err(Error::Value);
        }
        self.active = db.write(
            |tx, _| {
                current(tx, self.version, self.generation)?;
                resume(tx, now)
            },
            |_| {},
        )?;
        Ok(())
    }

    pub(super) fn observed_levels(&self, tx: &Transaction, base: Policy, now: Time) -> Result<crate::log::Levels> {
        current(tx, self.version, self.generation)?;
        Ok(resume(tx, now)?.map_or(base, |one| base.raised(one.extra)).levels)
    }

    pub fn expires(&self) -> Option<Time> {
        self.active.as_ref().map(|one| one.expires)
    }

    pub fn effective(&self, base: Policy, now: Time) -> Policy {
        self.active.as_ref().filter(|one| now < one.expires).map_or(base, |one| base.raised(one.extra))
    }

    pub fn show(&self, base: Policy, now: Time) -> LogLevels {
        let who = self.active.as_ref().filter(|one| now < one.expires).map(|one| (one.by, one.expires));
        self.effective(base, now).show(who)
    }

    /// Forward only canonical wishes, not the account or the deployment identity.
    pub fn extra(mut self, db: &Store, now: Time) -> Option<(String, String, Time)> {
        self.active.as_ref()?;
        let version = self.version;
        self.finish(db, Some(version), now).ok().flatten()
    }

    /// A transfer released the gate. The original run must still be current, even if
    /// there was no override at admission. Commit the new observation before forwarding it.
    pub fn finish(
        &mut self,
        db: &Store,
        version: Option<[u8; 32]>,
        now: Time,
    ) -> Result<Option<(String, String, Time)>> {
        self.refresh(db, version, now)?;
        Ok(self.active.as_ref().map(|one| {
            let words = one.extra.show(None);
            (words.log, words.slow, one.expires)
        }))
    }

    pub fn change(
        &mut self,
        db: &Store,
        me: &SignedIn,
        actor: Actor,
        change: &LogChange,
        base: Policy,
        now: Time,
    ) -> Result<LogLevels> {
        if db.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        let active = (change.minutes > 0).then(|| Temporary {
            extra: change.extra,
            by: me.id,
            expires: Time(now.0 + change.minutes * 60_000),
        });
        db.write(
            |tx, out| {
                LogChange::note(tx, out, me, actor, now)?;
                if let Some(one) = &active {
                    let words = one.extra.show(None);
                    let written = tx.execute(
                        "UPDATE temporary_log SET by_id = ?1, seen = ?2, expires = ?3, levels = ?4, slow = ?5
                         WHERE version = ?6 AND generation = ?7",
                        params![one.by, now.0, one.expires.0, words.log, words.slow, self.version, self.generation],
                    )?;
                    if written != 1 {
                        return Err(Error::Storage);
                    }
                } else {
                    current(tx, self.version, self.generation)?;
                    clear(tx)?;
                }
                Ok(())
            },
            |_| {},
        )?;
        self.active = active;
        Ok(self.show(base, now))
    }
}

fn clear(tx: &Transaction) -> Result<()> {
    tx.execute(
        "UPDATE temporary_log SET by_id = NULL, seen = NULL, expires = NULL, levels = NULL, slow = NULL
         WHERE by_id IS NOT NULL",
        [],
    )?;
    Ok(())
}

fn resume(tx: &Transaction, now: Time) -> Result<Option<Temporary>> {
    let sql = "SELECT by_id, seen, expires, levels, slow FROM temporary_log WHERE by_id IS NOT NULL";
    let saved = tx
        .query_row(sql, [], |r| {
            let extra = Policy::wish(&r.text(3)?, &r.text(4)?).ok();
            Ok((r.get(0)?, Time(r.get(1)?), Time(r.get(2)?), extra))
        })
        .optional()?;
    let Some((by, seen, expires, extra)) = saved else { return Ok(None) };
    if seen <= now
        && now < expires
        && let Some(extra) = extra
    {
        tx.execute("UPDATE temporary_log SET seen = ?1", [now.0])?;
        return Ok(Some(Temporary { extra, by, expires }));
    }
    // Once observed, expiry or a backwards jump cannot be undone by a later reading.
    clear(tx)?;
    Ok(None)
}

/// A delayed observation advances the current run's clock, but cannot start or replace a run.
pub(super) fn observe(tx: &Transaction, version: [u8; 32], generation: i64, now: Time) -> Result<()> {
    current(tx, version, generation)?;
    resume(tx, now)?;
    Ok(())
}

pub(super) fn observe_repair(db: &Store, version: [u8; 32], generation: i64, seen: Option<Time>) -> Result<()> {
    db.write(
        |tx, _| {
            current(tx, version, generation)?;
            match seen {
                Some(now) => resume(tx, now).map(drop),
                None => clear(tx),
            }
        },
        |_| {},
    )
}

pub(super) fn current(tx: &Transaction, version: [u8; 32], generation: i64) -> Result<()> {
    if !tx
        .prepare_cached("SELECT 1 FROM temporary_log WHERE version = ?1 AND generation = ?2")?
        .exists((version, generation))?
    {
        return Err(Error::Value);
    }
    Ok(())
}

impl Store {
    /// Reconcile independently of the caller's transaction, including on refused calls and alarms.
    pub fn log_run(&self, version: Option<[u8; 32]>, now: Time) -> Result<Option<LogRun>> {
        if self.kind() != Kind::Server {
            return Err(Error::WrongSchema);
        }
        self.write(
            |tx, _| {
                let Some(version) = version else {
                    clear(tx)?;
                    return Ok(None);
                };
                let previous = tx
                    .query_row("SELECT version, generation, started_at FROM temporary_log", [], |r| {
                        Ok((r.get::<_, [u8; 32]>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?))
                    })
                    .optional()?;
                let mut run =
                    LogRun { version, generation: previous.map_or(0, |row| row.1), started_at: now, active: None };
                if previous.is_none_or(|row| row.0 != version) {
                    // A transition and its new generation commit together, even on rollback to
                    // a previously observed version. Never wrap or reuse a generation.
                    run.generation = run.generation.checked_add(1).ok_or(Error::Value)?;
                    tx.execute("DELETE FROM diagnostic_repeats", [])?;
                    tx.execute("DELETE FROM diagnostic_budgets", [])?;
                    tx.execute("DELETE FROM diagnostic_guesses", [])?;
                    tx.execute("DELETE FROM diagnostic_clock", [])?;
                    tx.execute("DELETE FROM diagnostic_problems", [])?;
                    tx.execute(
                        "INSERT OR REPLACE INTO temporary_log(singleton, version, generation, started_at)
                                VALUES (1, ?1, ?2, ?3)",
                        params![version, run.generation, now.0],
                    )?;
                } else {
                    if let Some(started) = previous.and_then(|row| row.2) {
                        run.started_at = Time(started);
                    } else {
                        tx.execute("UPDATE temporary_log SET started_at = ?1", [now.0])?;
                    }
                    run.active = resume(tx, now)?;
                }
                Ok(Some(run))
            },
            |_| {},
        )
    }
}
