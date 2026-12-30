//! The Workspace owns the publication fence. Only retired names leave it for deletion.
use super::{
    Error, OptionalExtension, QueryResult, Result, Transaction,
    bind::params,
    files::LOOSE,
    lifecycle::{self, Key},
    uploads,
};
use crate::{download, identity::HOUR};
use moot_api::Time;
use serde::{Deserialize, Serialize};

const BATCH: i64 = 50;

/// After the last byte, before put or complete. No deadline on a client sending the body.
pub fn stage(tx: &Transaction, key: &Key, name: &str, digest: &str, now: Time) -> Result<i64> {
    lifecycle::gate(tx, key, false)?;
    if !download::valid_digest(name) || !download::valid_digest(digest) {
        return Err(Error::Value);
    }
    let sql = "INSERT INTO upload_cleanup(object_key, generation, sha256, state, due)
               SELECT ?1, ?2, ?3, 'staging', ?4 WHERE NOT EXISTS
               (SELECT 1 FROM upload_objects WHERE object_key = ?1) RETURNING id";
    Ok(tx.query_row(sql, params![name, key.generation, digest, now.0 + HOUR], |r| r.get(0))?)
}

/// Check before recording. Never trust a name alone: an expired or replayed publication
/// cannot use a later intent, even for the same digest.
pub fn staged(tx: &Transaction, key: &Key, name: &str, digest: &str, intent: i64) -> Result<bool> {
    let sql = "SELECT 1 FROM upload_cleanup WHERE id = ?1 AND object_key = ?2 AND generation = ?3
               AND sha256 = ?4 AND state = 'staging'";
    Ok(tx.prepare(sql)?.exists(params![intent, name, key.generation, digest])?)
}

/// In the publication transaction after recording, or after a confirmed discard.
pub fn consume(tx: &Transaction, key: &Key, name: &str, intent: i64) -> Result<()> {
    lifecycle::gate(tx, key, false)?;
    tx.execute(
        "DELETE FROM upload_cleanup WHERE id = ?1 AND object_key = ?2 AND generation = ?3 AND state = 'staging'",
        params![intent, name, key.generation],
    )?;
    Ok(())
}

/// Inside the write removing a message, file or avatar. Never pass these digests to R2.
pub fn retire(tx: &Transaction, removed: &[String], now: Time) -> Result<()> {
    for digest in removed {
        if let Some(name) = uploads::retire(tx, digest)? {
            tx.execute(
                "INSERT INTO upload_cleanup(object_key, state, due) VALUES (?1, 'retired', ?2)",
                params![name, now.0],
            )?;
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
pub struct Removal {
    name: String,
    id: i64,
    attempt: i64,
}

#[derive(Serialize)]
pub struct Plan {
    key: Key,
    wake: Option<i64>,
    removals: Vec<Removal>,
}

fn active(tx: &Transaction) -> Result<Option<Key>> {
    let sql = "SELECT server_id, address, incarnation, generation FROM workspace
               WHERE server_id IS NOT NULL AND NOT closed AND NOT purging";
    let key = tx
        .query_row(sql, [], |r| Ok(Key { id: r.get(0)?, address: r.get(1)?, stamp: r.get(2)?, generation: r.get(3)? }))
        .optional()?;
    Ok(key)
}

/// No workspace identity on the empty lookup object. Closing pauses expiration; sealed
/// workspaces belong exclusively to the prefix drain. Restore replans before returning.
pub fn plan(tx: &Transaction, now: Time, claim: bool) -> Result<Option<Plan>> {
    let Some(key) = active(tx)? else { return Ok(None) };
    let removals = if claim {
        let sql = "DELETE FROM files WHERE id IN (SELECT file_id FROM loose_uploads
                   WHERE created_at <= ?1 ORDER BY created_at LIMIT ?2) AND message_id IS NULL
                   AND NOT EXISTS (SELECT 1 FROM users WHERE avatar_file_id = files.id) RETURNING sha256";
        let expired =
            tx.prepare(sql)?.query_map([now.0 - LOOSE, BATCH], |r| r.get(0))?.collect::<QueryResult<Vec<_>>>()?;
        retire(tx, &expired, now)?;
        // Claim and fence together. An interrupted or rejected delete becomes due again.
        let sql = "UPDATE upload_cleanup SET due = ?2, attempt = attempt + 1,
                   state = CASE WHEN state = 'staging' THEN 'uncertain' ELSE state END
                   WHERE id IN (SELECT id FROM upload_cleanup WHERE due <= ?1 ORDER BY due LIMIT ?3)
                   AND NOT EXISTS (SELECT 1 FROM upload_objects WHERE object_key = upload_cleanup.object_key)
                   RETURNING object_key, id, attempt";
        let claimed = tx
            .prepare(sql)?
            .query_map([now.0, now.0 + 60_000, BATCH], |r| {
                Ok(Removal { name: r.get(0)?, id: r.get(1)?, attempt: r.get(2)? })
            })?
            .collect::<QueryResult<Vec<_>>>()?;
        let mut valid = Vec::new();
        for one in claimed {
            if download::valid_digest(&one.name) {
                valid.push(one);
            } else {
                // A malformed legacy name cannot identify an upload. Never send it to R2 or retry it forever.
                tx.execute("DELETE FROM upload_cleanup WHERE id = ?1", [one.id])?;
            }
        }
        valid
    } else {
        Vec::new()
    };
    let sql = "SELECT min(deadline) FROM (SELECT min(created_at) + ?1 AS deadline FROM loose_uploads
               UNION ALL SELECT min(due) FROM upload_cleanup)";
    let wake = tx.query_row(sql, [LOOSE], |r| r.get(0))?;
    Ok(Some(Plan { key, removals, wake }))
}

/// A timed-out put might still arrive. Follow its first successful deletion with one more
/// pass tomorrow. A replay of this acknowledgement cannot consume that later pass.
pub fn finish(tx: &Transaction, key: &Key, removals: &[Removal], now: Time) -> Result<()> {
    if active(tx)?.as_ref() != Some(key) {
        return Ok(()); // A later restore retries the retired name under its own generation.
    }
    let items = serde_json::to_string(removals)?;
    let claimed =
        "(id, attempt) IN (SELECT json_extract(value, '$.id'), json_extract(value, '$.attempt') FROM json_each(?1))";
    tx.execute(&format!("DELETE FROM upload_cleanup WHERE state = 'retired' AND {claimed}"), [&items])?;
    let sql = format!(
        "UPDATE upload_cleanup SET state = 'retired', attempt = attempt + 1, due = ?2
         WHERE state = 'uncertain' AND {claimed}"
    );
    tx.execute(&sql, params![items, now.0 + LOOSE])?;
    Ok(())
}
