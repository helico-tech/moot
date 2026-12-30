//! Workspace alone can preview a change. Only Server can charge a session across workspaces.
use moot_api::{ApiError, DeleteFile, Done, ErrorCode, Limit, Scope, Time};
use moot_server::identity::{self, Asks};
use moot_server::store::{
    self, Transaction,
    lifecycle::{self, Key, Membership},
    upload_cleanup,
};
use moot_server::{access, attachments, input, preview, row::Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{CallResult, Database, Principal, file_id};
use crate::server::unavailable;

/// Private confirmation of an authorized target, never read from the public request.
#[derive(Serialize, Deserialize, PartialEq)]
pub struct Checked {
    membership: Membership,
    token: Option<i64>,
    page: Option<Box<str>>,
    input: Value,
    seen: Vec<String>,
}

impl Checked {
    fn look(tx: &Transaction, asks: &Asks, row: &Row, fields: Value) -> store::Result<Self> {
        let caller = asks.caller()?;
        let input: DeleteFile = input::read(fields)?;
        file_id(input.file_id)?;
        let sure = input.sure;
        let found = attachments::ask_delete(tx, caller, input)?;
        if !sure {
            let workspace = Some(store::workspace(tx)?.name);
            let lines = found.lines.ok_or_else(unavailable)?;
            return Err(preview::sure_first(preview::about(workspace, row, lines, &found.input)).into());
        }
        Ok(Self {
            membership: lifecycle::active_membership(tx, caller.id)?,
            token: caller.token(),
            page: caller.page.clone(),
            seen: found.seen(),
            input: found.input,
        })
    }

    pub(super) fn prepare(
        db: &Database,
        asks: &Asks,
        row: &Row,
        fields: Value,
        now: Time,
    ) -> Result<CallResult, ApiError> {
        let checked = db.0.read(|tx| Self::look(tx, asks, row, fields))?;
        if checked.token.is_some() {
            db.0.charge_destroys(asks, now)?;
        }
        // Both credentials cross the same private boundary: only a confirmed change
        // may arm file cleanup, before its write on the next turn.
        Ok(CallResult::Commit(checked))
    }

    /// Recheck the caller and preview inside the write. Retirement, replay and the action
    /// must commit together, before the alarm can remove any bytes.
    pub(super) fn commit(
        self,
        db: &Database,
        key: &Key,
        principal: &Principal,
        row: &Row,
        now: Time,
    ) -> Result<Value, ApiError> {
        if row.id != "file.delete"
            || row.scope != Scope::Workspace
            || row.on_top != Some(Limit::Destroys)
            || row.needs_a_person()
        {
            return Err(unavailable());
        }
        Ok(db.0.write(
            |tx, out| {
                let caller =
                    principal.identify(tx, key, self.page.as_deref(), now)?.ok_or_else(|| match principal {
                        Principal::Session { .. } => identity::no_workspace(),
                        Principal::Bearer(_) => identity::sign_in_first(),
                    })?;
                let asks = Asks { account: None, caller: Some(caller) };
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, row, Some(&self.input))?;
                let fields = Value::Object(input::fields(row, self.input.clone())?);
                if Self::look(tx, &asks, row, fields)? != self {
                    return Err(ApiError::new(ErrorCode::Conflict, "This changed since you looked. Look again.").into());
                }
                let actor = asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None)?;
                let digest = attachments::delete(tx, out, &input::read(self.input)?, asks.caller()?, actor, now)?;
                upload_cleanup::retire(tx, &[digest], now)?;
                Ok(serde_json::to_value(Done {})?)
            },
            |_| {},
        )?)
    }
}
