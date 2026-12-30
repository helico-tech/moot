//! The Server owns the run. A new entry Worker or an evicted isolate cannot start or restore one.
use moot_api::{LogLevels, Time};

use super::{Actor, Error, Kind, OptionalExtension, Result, Store, Transaction, params};
use crate::LogChange;
use crate::identity::SignedIn;
use crate::log::Policy;

pub struct LogRun {
    version: [u8; 32],
    active: Option<Temporary>,
}

struct Temporary {
    extra: Policy,
    by: i64,
    expires: Time,
}

impl LogRun {
    pub fn expires(&self) -> Option<Time> {
        self.active.as_ref().map(|one| one.expires)
    }

    pub fn effective(&self, base: Policy, now: Time) -> Policy {
        self.active.as_ref().filter(|one| now < one.expires).map_or(base, |one| base.raised(one.extra))
    }

    /// Forward only canonical wishes, not the account or the deployment identity.
    pub fn extra(self, db: &Store, now: Time) -> Option<(String, String, Time)> {
        self.active?;
        // The Server turn spans the workspace hop, but its clock may have moved either way.
        // Commit the new observation before forwarding anything. Failure leaves the reply alone.
        let one = db.write(|tx, _| resume(tx, now), |_| {}).ok()??;
        let words = one.extra.show(None);
        Some((words.log, words.slow, one.expires))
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
                         WHERE version = ?6",
                        params![one.by, now.0, one.expires.0, words.log, words.slow, self.version],
                    )?;
                    if written != 1 {
                        return Err(Error::Storage);
                    }
                } else {
                    clear(tx)?;
                }
                Ok(())
            },
            |_| {},
        )?;
        self.active = active;
        Ok(self.effective(base, now).show(self.active.as_ref().map(|one| (one.by, one.expires))))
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
                let previous =
                    tx.query_row("SELECT version FROM temporary_log", [], |r| r.get::<_, [u8; 32]>(0)).optional()?;
                let mut run = LogRun { version, active: None };
                if previous != Some(version) {
                    // Bounded by the problem and hold caps. Never attribute old assets to a new run.
                    tx.execute("DELETE FROM diagnostic_repeats", [])?;
                    tx.execute("DELETE FROM diagnostic_budgets", [])?;
                    tx.execute("DELETE FROM diagnostic_clock", [])?;
                    tx.execute("DELETE FROM diagnostic_problems", [])?;
                    tx.execute("INSERT OR REPLACE INTO temporary_log(singleton, version) VALUES (1, ?1)", [version])?;
                } else {
                    run.active = resume(tx, now)?;
                }
                Ok(Some(run))
            },
            |_| {},
        )
    }
}
