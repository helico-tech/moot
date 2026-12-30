//! Workspace alone can preview a change. Only Server can charge a session across workspaces.
use moot_api::{ApiError, DeleteFile, DeleteMessage, Done, ErrorCode, Limit, Scope, Time};
use moot_server::identity::Asks;
use moot_server::store::{
    self, Transaction,
    lifecycle::{self, Key, Membership},
    upload_cleanup,
};
use moot_server::{
    access, attachments, chat, history, input, invitations, preview, removal,
    row::Row,
    workspace_tokens::{self, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{CallResult, CommitReply, Database, Principal, exact_id};
use crate::server::unavailable;

/// Never read from the public request. Names have already been replaced with ids.
#[derive(Serialize, Deserialize, PartialEq)]
pub struct Checked {
    membership: Membership,
    token: Option<i64>,
    page: Option<Box<str>>,
    input: Value,
    seen: Option<Vec<String>>,
    pub(crate) revoking: Option<Target>,
}

impl Checked {
    pub(super) fn webhook(&self) -> Option<i64> {
        self.input["webhook_id"].as_i64()
    }

    pub(super) fn look(tx: &Transaction, asks: &Asks, row: &Row, fields: Value, now: Time) -> store::Result<Self> {
        let caller = asks.caller()?;
        let sure = fields.get("sure").and_then(Value::as_bool) == Some(true);
        let membership = lifecycle::active_membership(tx, caller.id)?;
        let checked = |input, seen, revoking| Self {
            membership,
            token: caller.token(),
            page: caller.page.clone(),
            input,
            seen,
            revoking,
        };
        let mut revoking = None;
        let found = match row.id {
            "file.delete" => {
                let input: DeleteFile = input::read(fields)?;
                exact_id(input.file_id, attachments::gone)?;
                attachments::ask_delete(tx, caller, input)?
            }
            "message.delete" => {
                let input: DeleteMessage = input::read(fields)?;
                exact_id(input.message_id, history::gone)?;
                removal::ask_delete(tx, caller, input, now)?
            }
            "token.revoke" => {
                let (asked, target) = workspace_tokens::ask_revoke(tx, caller, input::read(fields)?, now)?;
                revoking = Some(target);
                asked
            }
            "webhook.delete" => moot_server::webhooks::ask_delete(tx, caller, input::read(fields)?, now)?,
            "invite.revoke" => invitations::asks::revoke(tx, caller, input::read(fields)?, now)?,
            "channel.archive" => chat::asks::archive(tx, caller, input::read(fields)?)?,
            "channel.leave" => chat::asks::leave(tx, caller, input::read(fields)?)?,
            "channel.add_member" => chat::asks::add_member(tx, caller, input::read(fields)?)?,
            "channel.remove_member" => chat::asks::remove_member(tx, caller, input::read(fields)?)?,
            // Every overwrite counts after input validation, even if the handler later refuses it.
            "message.edit" => return Ok(checked(fields, None, None)),
            _ => return Err(unavailable().into()),
        };
        if !sure && let Some(lines) = found.lines {
            let workspace = Some(store::workspace(tx)?.name);
            return Err(preview::sure_first(preview::about(workspace, row, lines, &found.input)).into());
        }
        let seen = found.lines.as_ref().map(|_| found.seen());
        Ok(checked(found.input, seen, revoking))
    }

    /// Confirmed revocations and deletions need another turn after Workspace charged the bearer.
    pub(crate) fn bearer_commit(&self, op: &str) -> bool {
        self.token.is_some()
            && self.seen.is_some()
            && matches!(
                (op, self.revoking),
                ("webhook.delete" | "invite.revoke" | "file.delete" | "message.delete", None)
                    | ("token.revoke", Some(_))
            )
    }

    /// A preview has already returned an error from `look`. A successful lookup can
    /// still commit here without a second turn, including leaving a public channel.
    pub(super) fn handoff(&self, op: &str) -> bool {
        if self.token.is_some() {
            self.bearer_commit(op)
        } else {
            op != "channel.add_member" && (self.seen.is_some() || op == "message.edit")
        }
    }

    pub(super) fn prepare(
        db: &Database,
        key: &Key,
        principal: &Principal,
        asks: &Asks,
        row: &Row,
        fields: Value,
        now: Time,
    ) -> Result<CallResult, ApiError> {
        let checked = db.0.read(|tx| Self::look(tx, asks, row, fields, now))?;
        // As in question::meant, no charge for a harmless change or a browser adding someone.
        if checked.token.is_some() && (checked.seen.is_some() || row.id == "message.edit") {
            db.0.charge_destroys(asks, now)?;
        }
        if checked.handoff(row.id) {
            return Ok(CallResult::Commit(checked));
        }
        checked.commit(db, key, principal, row, now, None).answer.map(CallResult::Answer)
    }

    /// The second turn takes no ordinary allowance. Recheck access and the exact preview in
    /// the write, so even a changed membership count cannot turn one answer into another.
    pub(super) fn commit(
        self,
        db: &Database,
        key: &Key,
        principal: &Principal,
        row: &Row,
        now: Time,
        waited_ms: Option<f64>,
    ) -> CommitReply {
        if row.scope != Scope::Workspace || row.on_top != Some(Limit::Destroys) || row.needs_a_person() {
            return CommitReply::new(Err(unavailable()), false, waited_ms);
        }
        let mut touch = None;
        let result = db.0.write(
            |tx, out| {
                let asks = principal.recheck(tx, key, self.page.as_deref(), now)?;
                if self.bearer_commit(row.id) {
                    touch = Some(asks.caller()?.clone());
                }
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
                    "file.delete" | "message.delete" => {
                        let actor = actor()?;
                        let removed = if row.id == "file.delete" {
                            vec![attachments::delete(tx, out, &input::read(fields)?, caller, actor, now)?]
                        } else {
                            removal::delete(tx, out, &input::read(fields)?, caller, actor, now)?
                        };
                        upload_cleanup::retire(tx, &removed, now)?;
                        serde_json::to_value(Done {})?
                    }
                    "webhook.delete" => {
                        let input: moot_api::DeleteWebhook = input::read(fields)?;
                        moot_server::webhooks::delete(tx, out, caller, input.webhook_id, actor()?, now)?;
                        serde_json::to_value(Done {})?
                    }
                    "token.revoke" => serde_json::to_value(workspace_tokens::revoke(
                        tx,
                        out,
                        caller,
                        input::read(fields)?,
                        actor()?,
                        now,
                    )?)?,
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
        );
        let not_noted = touch.is_some_and(|caller| db.touch_token(&caller, now));
        CommitReply::new(result.map_err(Into::into), not_noted, waited_ms)
    }
}
