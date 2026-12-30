//! Workspace alone can preview a change. Only Server can charge a session across workspaces.
use moot_api::{ApiError, ErrorCode, Limit, Scope, Time};
use moot_server::identity::Asks;
use moot_server::store::{self, Store, Transaction, lifecycle::Key};
use moot_server::{access, chat, history, input, invitations, preview, row::Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Principal;
use crate::server::unavailable;

/// Private RPC result, separate from anything an operation can return.
#[derive(Serialize, Deserialize)]
pub enum CallResult {
    Answer(Value),
    Charge(Checked),
}

/// Never read from the public request. Names have already been replaced with ids.
#[derive(Serialize, Deserialize, PartialEq)]
pub struct Checked {
    user: i64,
    token: Option<i64>,
    input: Value,
    lines: Option<Vec<String>>,
}

impl Checked {
    fn look(tx: &Transaction, asks: &Asks, row: &Row, fields: Value, now: Time) -> store::Result<Self> {
        let caller = asks.caller()?;
        let sure = fields.get("sure").and_then(Value::as_bool) == Some(true);
        let found = match row.id {
            "invite.revoke" => invitations::asks::revoke(tx, caller, input::read(fields)?, now)?,
            "channel.archive" => chat::asks::archive(tx, caller, input::read(fields)?)?,
            "channel.leave" => chat::asks::leave(tx, caller, input::read(fields)?)?,
            "channel.add_member" => chat::asks::add_member(tx, caller, input::read(fields)?)?,
            "channel.remove_member" => chat::asks::remove_member(tx, caller, input::read(fields)?)?,
            // Every overwrite counts after input validation, even if the handler later refuses it.
            "message.edit" => return Ok(Self { user: caller.id, token: caller.token(), input: fields, lines: None }),
            _ => return Err(unavailable().into()),
        };
        if !sure && let Some(lines) = found.lines {
            let workspace = Some(store::workspace(tx)?.name);
            return Err(preview::sure_first(preview::about(workspace, row, lines, &found.input)).into());
        }
        Ok(Self { user: caller.id, token: caller.token(), input: found.input, lines: found.lines })
    }

    pub(super) fn prepare(
        db: &Store,
        key: &Key,
        principal: &Principal,
        asks: &Asks,
        row: &Row,
        fields: Value,
        now: Time,
    ) -> Result<CallResult, ApiError> {
        let checked = db.read(|tx| Self::look(tx, asks, row, fields, now))?;
        // As in question::meant, no charge for a harmless change or a browser adding someone.
        if checked.lines.is_some() || row.id == "message.edit" {
            if checked.token.is_some() {
                db.charge_destroys(asks, now)?;
            } else if row.id != "channel.add_member" {
                return Ok(CallResult::Charge(checked));
            }
        }
        checked.commit(db, key, principal, row, now).map(CallResult::Answer)
    }

    /// The second turn takes no ordinary allowance. Recheck access and the exact preview in
    /// the write, so even a changed membership count cannot turn one answer into another.
    pub(super) fn commit(
        self,
        db: &Store,
        key: &Key,
        principal: &Principal,
        row: &Row,
        now: Time,
    ) -> Result<Value, ApiError> {
        if row.scope != Scope::Workspace || row.on_top != Some(Limit::Destroys) || row.needs_a_person() {
            return Err(unavailable());
        }
        Ok(db.write(
            |tx, out| {
                let asks = principal.identify(tx, key, None, now)?;
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, row, Some(&self.input))?;
                let fields = Value::Object(input::fields(row, self.input.clone())?);
                if Self::look(tx, &asks, row, fields, now)? != self {
                    return Err(ApiError::new(ErrorCode::Conflict, "This changed since you looked. Look again.").into());
                }
                let caller = asks.caller()?;
                let actor = || asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None);
                let fields = self.input;
                Ok(match row.id {
                    "invite.revoke" => serde_json::to_value(invitations::revoke(
                        tx,
                        out,
                        caller,
                        input::read(fields)?,
                        actor()?,
                        now,
                    )?)?,
                    "channel.archive" => {
                        serde_json::to_value(chat::archive(tx, out, caller, input::read(fields)?, actor()?, now)?)?
                    }
                    "channel.leave" => serde_json::to_value(chat::leave(tx, out, caller, input::read(fields)?)?)?,
                    "channel.add_member" => {
                        serde_json::to_value(chat::add_member(tx, out, caller, input::read(fields)?, now)?)?
                    }
                    "channel.remove_member" => {
                        serde_json::to_value(chat::remove_member(tx, out, caller, input::read(fields)?, actor()?)?)?
                    }
                    "message.edit" => {
                        let edit = history::edit(caller.id, input::read(fields)?, now)?;
                        serde_json::to_value(edit(tx, out)?)?
                    }
                    _ => return Err(unavailable().into()),
                })
            },
            |_| {},
        )?)
    }
}
