//! Operator keys are not ordinary links. Forgetting a link is safe; forgetting a retired
//! dashboard key would let an old deployment bring it back.
use super::{OptionalExtension, Out, Result, Transaction, params};
use crate::{bucket, secrets, text};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::{ApiError, ErrorCode, Limit, Time};
use sha2::{Sha256, digest::CtOutput};
use std::net::IpAddr;
use std::time::Duration;

type Fingerprint = [u8; 32];
const WINDOW: i64 = 10 * 60_000;

fn fingerprint(secret: &str) -> Option<Fingerprint> {
    let mut bytes = [0; 32];
    if !secrets::is_secret(secret) || URL_SAFE_NO_PAD.decode_slice(secret, &mut bytes).ok()? != bytes.len() {
        return None;
    }
    Some(secrets::hash(secret))
}

fn matches(one: Fingerprint, other: Fingerprint) -> bool {
    CtOutput::<Sha256>::new(one.into()) == CtOutput::<Sha256>::new(other.into())
}

#[derive(Default)]
pub struct Keys {
    setup: Option<Fingerprint>,
    rescue: Option<Rescue>,
}

struct Rescue {
    key: Fingerprint,
    account: i64,
    activated: i64,
}

/// Bind once to this deployment, not once per isolate. In particular a failed request cannot
/// roll back retirement. Only operator-supplied fingerprints ever enter this table.
fn observe(
    tx: &Transaction,
    purpose: &str,
    key: Option<Fingerprint>,
    binding: Fingerprint,
    account: Option<i64>,
    valid: bool,
) -> Result<bool> {
    // Nearly every cold start finds what is already there. Look first, and write only a change: storage
    // that takes no more writes must not keep the object from starting, or nobody could read either.
    let Some(key) = key else {
        if tx.prepare_cached("SELECT 1 FROM access_keys WHERE purpose = ?1 AND active = 1")?.exists([purpose])? {
            tx.execute("UPDATE access_keys SET active = 0 WHERE purpose = ?1 AND active = 1", [purpose])?;
        }
        return Ok(false);
    };
    let stale = "purpose = ?1 AND active = 1 AND (fingerprint != ?2 OR binding != ?3 OR NOT ?4)";
    if tx
        .prepare_cached(&format!("SELECT 1 FROM access_keys WHERE {stale}"))?
        .exists(params![purpose, key, binding, valid])?
    {
        tx.execute(&format!("UPDATE access_keys SET active = 0 WHERE {stale}"), params![purpose, key, binding, valid])?;
    }
    if !tx.prepare_cached("SELECT 1 FROM access_keys WHERE fingerprint = ?1")?.exists([key])? {
        tx.execute(
            "INSERT INTO access_keys (fingerprint, purpose, binding, account_id, active) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![key, purpose, binding, account, valid],
        )?;
    }
    Ok(tx.prepare_cached("SELECT 1 FROM access_keys WHERE purpose = ?1 AND active = 1 AND fingerprint = ?2 AND binding = ?3 AND account_id IS ?4")?
        .exists(params![purpose, key, binding, account])?)
}

fn target(tx: &Transaction, input: &str, key: Fingerprint, now: Time) -> Result<Option<Rescue>> {
    let Some((handle, rest)) = input.split_once(':') else { return Ok(None) };
    let Some((at, secret)) = rest.split_once(':') else { return Ok(None) };
    if secret.contains(':') || !at.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(None);
    }
    let Ok(activated) = at.parse::<i64>() else { return Ok(None) };
    if activated > now.0 || activated <= now.0 - WINDOW || text::handle(handle).as_deref() != Ok(handle) {
        return Ok(None);
    }
    let sql = "SELECT id FROM accounts WHERE handle = ?1 AND server_admin AND created_at < ?2 AND changed_at < ?2";
    let id = tx.query_row(sql, params![handle, activated], |row| row.get(0)).optional()?;
    Ok(id.map(|account| Rescue { key, account, activated }))
}

impl Keys {
    /// Called by the Server object with its own bindings. The operator fixes the start of the
    /// window before deployment. An idle object, a restart and an incorrect guess cannot reset it.
    pub fn configure(
        tx: &Transaction,
        setup: &str,
        rescue: &str,
        version: &str,
        site: &str,
        now: Time,
    ) -> Result<Self> {
        let key = fingerprint(setup);
        let empty = !super::has_accounts(tx)?
            && !tx
                .prepare_cached("SELECT 1 FROM access_keys WHERE purpose = 'setup' AND used_at IS NOT NULL")?
                .exists([])?;
        let enabled = observe(tx, "setup", key, secrets::hash(site), None, empty)?;
        let setup = key.filter(|_| enabled);
        let key = rescue.rsplit(':').next().and_then(fingerprint);
        let target = match key {
            Some(key) if !version.is_empty() => target(tx, rescue, key, now)?,
            _ => None,
        };
        let binding = secrets::hash(&format!("{version}\0{site}\0{rescue}"));
        let id = target.as_ref().map(|one| one.account);
        let enabled = observe(tx, "rescue", key, binding, id, target.is_some())?;
        Ok(Self { setup, rescue: target.filter(|_| enabled) })
    }

    pub fn check_setup(&self, tx: &Transaction, token: Fingerprint) -> Result<()> {
        if super::has_accounts(tx)? {
            return Err(ApiError::new(ErrorCode::Conflict, "moot is already set up.").into());
        }
        if self.setup.is_some_and(|key| matches(key, token))
            && tx
                .prepare_cached(
                    "SELECT 1 FROM access_keys WHERE purpose = 'setup' AND active = 1 AND fingerprint = ?1",
                )?
                .exists([token])?
        {
            return Ok(());
        }
        Err(ApiError::new(ErrorCode::NotFound, "This setup link doesn’t work.").into())
    }

    pub fn finish_setup(&self, tx: &Transaction, out: &mut Out, account: i64, now: Time) -> Result<()> {
        let key = self.setup.ok_or(super::Error::Value)?;
        consume(tx, "setup", key, now)?;
        out.setup(account);
        Ok(())
    }

    /// Remember expiry separately from a refused login. A clock step must not undo it.
    pub fn expire(&self, tx: &Transaction, now: Time) -> Result<()> {
        if let Some(one) = &self.rescue
            && (now.0 < one.activated || now.0 >= one.activated + WINDOW)
        {
            tx.execute("UPDATE access_keys SET active = 0 WHERE active = 1 AND fingerprint = ?1", [one.key])?;
        }
        Ok(())
    }

    pub fn use_link(&self, tx: &Transaction, out: &mut Out, token: Fingerprint, now: Time) -> Result<i64> {
        let Some(one) = self.rescue.as_ref().filter(|one| matches(one.key, token)) else {
            return super::use_sign_in_link(tx, &token, now);
        };
        if now.0 < one.activated || now.0 >= one.activated + WINDOW || !super::account(tx, one.account)?.server_admin {
            return Err(invalid_link().into());
        }
        consume(tx, "rescue", one.key, now)?;
        out.rescue(one.account);
        Ok(one.account)
    }
}

fn invalid_link() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "This link doesn’t work.")
}

fn consume(tx: &Transaction, purpose: &str, key: Fingerprint, now: Time) -> Result<()> {
    if tx.execute(
        "UPDATE access_keys SET active = 0, used_at = ?1 WHERE purpose = ?2 AND fingerprint = ?3 AND active = 1",
        params![now.0, purpose, key],
    )? != 1
    {
        return Err(invalid_link().into());
    }
    Ok(())
}

pub(super) fn capacity() -> i64 {
    (Limit::Links.every() * Limit::Links.size()).as_millis() as i64
}

pub(super) fn remove_full(tx: &Transaction, now: Time, limit: i64) -> Result<i64> {
    let removed = tx.execute(
        "DELETE FROM link_limits WHERE rowid IN
         (SELECT rowid FROM link_limits WHERE full_at <= ?1 ORDER BY full_at LIMIT ?2)",
        [now.0, limit],
    )?;
    Ok(removed as i64)
}

/// Even a refusal commits the elapsed refill. On a backwards step, move the remaining
/// debt to the new clock without adding time to the wait. Pre-upgrade rows keep full_at.
pub fn charge(tx: &Transaction, ip: IpAddr, now: Time) -> Result<Option<ApiError>> {
    let address = secrets::hash(&ip.to_string());
    let saved: Option<(i64, Option<i64>)> = tx
        .query_row("SELECT full_at, charged_at FROM link_limits WHERE address = ?1", [address], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let (full, charged) = saved.unwrap_or((now.0, None));
    let debt = (full - charged.unwrap_or(now.0).max(now.0)).clamp(0, capacity());
    let step = Limit::Links.every().as_millis() as i64;
    let wait = debt + step - capacity();
    let next = now.0 + debt + if wait > 0 { 0 } else { step };
    if saved != Some((next, Some(now.0))) {
        tx.execute(
            "INSERT INTO link_limits (address, full_at, charged_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(address) DO UPDATE SET full_at = excluded.full_at, charged_at = excluded.charged_at",
            params![address, next, now.0],
        )?;
    }
    if saved.is_none() {
        // A burst of distinct addresses can outpace an alarm. Keep the insertion path bounded too.
        remove_full(tx, now, 8)?;
    }
    // A refusal waits at most one refill: debt is capped at capacity above.
    Ok((wait > 0).then(|| bucket::too_many(Duration::from_millis(wait as u64))))
}
