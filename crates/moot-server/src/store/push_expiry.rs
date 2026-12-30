//! Server schedules the session checks. Only Workspace sees or removes subscriptions.
use super::{
    Error, OptionalExtension, QueryResult, Result, Transaction,
    accounts::SESSION,
    bind::params,
    lifecycle::{self, Key},
};
use moot_api::Time;
use serde::{Deserialize, Serialize};

const PAGE: usize = 32;

/// Only the original session can keep a matching browser turned off. The row id
/// alone is reusable; do not send the endpoint or browser keys back to Server.
#[cfg(feature = "worker-checks")]
#[derive(Serialize, Deserialize)]
pub struct Off {
    id: i64,
    pub session: i64,
}

#[cfg(feature = "worker-checks")]
impl Off {
    pub fn matching(tx: &Transaction, new: &super::Subscription) -> Result<Option<Self>> {
        let sql =
            "SELECT id, session_id FROM push_subscriptions WHERE user_id = ?1 AND endpoint = ?2 AND auth = ?3 AND off";
        Ok(tx
            .query_row(sql, params![new.user_id, new.endpoint, new.auth], |r| {
                Ok(Self { id: r.get(0)?, session: r.get(1)? })
            })
            .optional()?)
    }

    /// In the same transaction as add_subscription. If the opt-out changed,
    /// the ordinary keep check still sees it and can refuse the refresh.
    pub fn remove(self, tx: &Transaction, new: &super::Subscription) -> Result<()> {
        tx.execute(
            "DELETE FROM push_subscriptions WHERE id = ?1 AND session_id = ?2 AND user_id = ?3
                    AND endpoint = ?4 AND auth = ?5 AND off",
            params![self.id, self.session, new.user_id, new.endpoint, new.auth],
        )?;
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Check {
    Scan { after: i64, through: Option<i64> },
    Sessions { due: Vec<i64>, ended: Vec<i64> },
}

#[derive(Serialize, Deserialize)]
pub struct Page {
    sessions: Vec<i64>,
    next: Option<(i64, i64)>,
}

/// The session id is AUTOINCREMENT, never reissued. A browser can move to a new
/// session while a previous check is being retried; never delete by endpoint.
pub fn check(tx: &Transaction, key: &Key, check: Check) -> Result<Page> {
    lifecycle::gate(tx, key, false)?;
    match check {
        Check::Scan { after, through } => {
            // Bound the initial scan even while new (already watched) browsers arrive.
            let through = match through {
                Some(id) => id,
                None => tx.query_row("SELECT coalesce(max(id), 0) FROM push_subscriptions", [], |r| r.get(0))?,
            };
            let rows = tx
                .prepare_cached(
                    "SELECT id, session_id FROM push_subscriptions WHERE id > ?1 AND id <= ?2 ORDER BY id LIMIT ?3",
                )?
                .query_map([after, through, PAGE as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<QueryResult<Vec<(i64, i64)>>>()?;
            let next = rows.last().filter(|(id, _)| rows.len() == PAGE && *id < through).map(|(id, _)| (*id, through));
            Ok(Page { sessions: rows.into_iter().map(|(_, session)| session).collect(), next })
        }
        Check::Sessions { due, ended } => {
            if due.len() > PAGE || ended.len() > PAGE {
                return Err(Error::Value);
            }
            // This also removes off rows. The revision triggers cancel waiting intents.
            tx.execute(
                "DELETE FROM push_subscriptions WHERE id IN (SELECT id FROM push_subscriptions INDEXED BY push_session
                WHERE session_id IN (SELECT value FROM json_each(?1)) LIMIT ?2)",
                params![serde_json::to_string(&ended)?, PAGE as i64],
            )?;
            let mut remains = tx.prepare_cached("SELECT 1 FROM push_subscriptions WHERE session_id = ?1 LIMIT 1")?;
            let mut sessions = Vec::new();
            for id in due {
                if remains.exists([id])? {
                    sessions.push(id);
                }
            }
            Ok(Page { sessions, next: None })
        }
    }
}

// Server only below. An extension needs no write here: recheck the session at its old deadline.
pub fn deadline(tx: &Transaction, session: i64) -> Result<i64> {
    let used: Option<i64> =
        tx.query_row("SELECT last_used_at FROM sessions WHERE id = ?1", [session], |r| r.get(0)).optional()?;
    Ok(used.map_or(0, |at| at + SESSION))
}

fn remember(tx: &Transaction, workspace: i64, session: i64, due: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO push_watch(workspace,session,due) VALUES (?1,?2,?3)
        ON CONFLICT(workspace,session) DO UPDATE SET due = excluded.due",
        [workspace, session, due],
    )?;
    Ok(())
}

#[cfg(feature = "worker-checks")]
pub fn watch(tx: &Transaction, key: &Key, session: i64, now: Time) -> Result<Time> {
    if lifecycle::route(tx, &key.address)?.as_ref() != Some(key) {
        return Err(crate::identity::no_workspace().into());
    }
    let due = deadline(tx, session)?;
    if due <= now.0 {
        return Err(crate::identity::sign_in_first().into());
    }
    remember(tx, key.id, session, due)?;
    tx.execute(
        "INSERT INTO push_cleanup(workspace,due) VALUES (?1,?2)
        ON CONFLICT(workspace) DO UPDATE SET due = min(due, excluded.due)",
        [key.id, due],
    )?;
    Ok(Time(due))
}

pub fn wake(tx: &Transaction) -> Result<Option<i64>> {
    Ok(tx
        .query_row("SELECT max(due,retry) FROM push_cleanup ORDER BY max(due,retry), workspace LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Move this workspace behind the other due ones before the handoff. No cursor
/// advances on a failed RPC, even if the remote deletion actually committed.
pub fn visit(tx: &Transaction, now: Time) -> Result<Option<(Key, Check)>> {
    let Some((id, after, through)) = tx
        .query_row(
            "SELECT workspace, after_id, through_id FROM push_cleanup WHERE max(due,retry) <= ?1
             ORDER BY max(due,retry), workspace LIMIT 1",
            [now.0],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get(2)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let open = tx
        .prepare_cached("SELECT 1 FROM workspaces WHERE id = ?1 AND ready AND deleted_at IS NULL AND NOT purging")?
        .exists([id])?;
    if !open {
        // No RPC to a closed or purged object. A restore starts its own scan.
        tx.execute(
            "DELETE FROM push_watch WHERE workspace = ?1 AND session IN
             (SELECT session FROM push_watch WHERE workspace = ?1 ORDER BY due,session LIMIT ?2)",
            [id, PAGE as i64],
        )?;
        plan(tx, id, None, now)?;
        // If the row still exists after final purge, drain the next page promptly.
        tx.execute(
            "UPDATE push_cleanup SET due = ?2 WHERE workspace = ?1 AND NOT EXISTS (SELECT 1 FROM workspaces WHERE id = ?1)",
            [id, now.0 + 100],
        )?;
        return Ok(None);
    }
    tx.execute("UPDATE push_cleanup SET retry = ?2 WHERE workspace = ?1", [id, now.0 + 60_000])?;
    let key = lifecycle::by_id(tx, id)?.key;
    if lifecycle::route(tx, &key.address)?.as_ref() != Some(&key) {
        return Ok(None);
    }
    let check = if let Some(after) = after {
        Check::Scan { after, through }
    } else {
        let due = tx
            .prepare_cached(
                "SELECT session FROM push_watch WHERE workspace = ?1 AND due <= ?2 ORDER BY due,session LIMIT ?3",
            )?
            .query_map([id, now.0, PAGE as i64], |r| r.get(0))?
            .collect::<QueryResult<Vec<i64>>>()?;
        if due.is_empty() {
            plan(tx, id, None, now)?;
            return Ok(None);
        }
        let mut ended = Vec::new();
        for &session in &due {
            if deadline(tx, session)? <= now.0 {
                ended.push(session);
            }
        }
        Check::Sessions { due, ended }
    };
    Ok(Some((key, check)))
}

pub fn finish(tx: &Transaction, key: &Key, check: &Check, page: Page, now: Time) -> Result<()> {
    if lifecycle::route(tx, &key.address)?.as_ref() != Some(key) || page.sessions.len() > PAGE {
        return Err(Error::WrongSchema);
    }
    if let Check::Sessions { due, .. } = check {
        for &session in due {
            if !page.sessions.contains(&session) {
                tx.execute("DELETE FROM push_watch WHERE workspace = ?1 AND session = ?2", [key.id, session])?;
            }
        }
    }
    for session in page.sessions {
        remember(tx, key.id, session, deadline(tx, session)?)?;
    }
    plan(tx, key.id, page.next, now)
}

fn plan(tx: &Transaction, id: i64, cursor: Option<(i64, i64)>, now: Time) -> Result<()> {
    let next: Option<i64> = tx.query_row("SELECT min(due) FROM push_watch WHERE workspace = ?1", [id], |r| r.get(0))?;
    let due = match (cursor, next) {
        (None, None) => {
            tx.execute("DELETE FROM push_cleanup WHERE workspace = ?1", [id])?;
            return Ok(());
        }
        (None, Some(at)) if at > now.0 => at,
        _ => now.0 + 100,
    };
    tx.execute(
        "UPDATE push_cleanup SET due = ?2, retry = 0, after_id = ?3, through_id = ?4 WHERE workspace = ?1",
        params![id, due, cursor.map(|c| c.0), cursor.map(|c| c.1)],
    )?;
    Ok(())
}
