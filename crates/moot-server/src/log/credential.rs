//! The per-call identity is only for the individual warning, never for a repeat or problem.
use super::{AskedHow, Levels, Number, Record, Saved, Time, event, line, row, via};
use moot_api::Scope;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum CredentialEvent {
    BadSession,
    BadToken,
    SessionNotNoted,
    ServerTokenNotNoted,
    TokenNotNoted,
}

pub struct CredentialCall {
    pub op: &'static str,
    pub how: AskedHow,
    pub number: Number,
    pub account: Option<i64>,
    pub member: Option<(i64, i64)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedCredential {
    credential: CredentialEvent,
    op: String,
    workspace: Option<i64>,
}

impl SavedCredential {
    pub(super) fn record(&self) -> Option<Record> {
        use CredentialEvent::*;
        let op = row::find(&self.op)?;
        let bad = matches!(self.credential, BadSession | BadToken);
        if self.workspace.is_some_and(|id| !(1..=9_007_199_254_740_991).contains(&id))
            || self.workspace.is_some() != (!bad && op.scope == Scope::Workspace)
        {
            return None;
        }
        let mut record = match self.credential {
            BadSession => Record::from(event::auth::bad_key { kind: "session" }),
            BadToken => Record::from(event::auth::bad_key { kind: "token" }),
            other => {
                let what = match other {
                    SessionNotNoted => "session",
                    ServerTokenNotNoted if self.workspace.is_none() => "server_token",
                    TokenNotNoted if self.workspace.is_some() => "token",
                    _ => return None,
                };
                Record::from(event::db::not_noted { what, workspace: self.workspace, cause: "unavailable".into() })
            }
        };
        record.fields.push(("op", op.id.into()));
        Some(record)
    }
}

impl CredentialCall {
    pub(crate) fn observation(
        &self,
        credential: CredentialEvent,
        now: Time,
        levels: Levels,
    ) -> Option<(Saved, &'static line::Row, String, Option<String>)> {
        let saved = SavedCredential { credential, op: self.op.into(), workspace: self.member.map(|(id, _)| id) };
        let record = saved.record()?;
        let row = record.row;
        let key = row.key(&record.fields);
        let line = record.json(now, levels, |fields| {
            line::put(fields, true, "via", &via(self.how).into());
            if row.level <= line::Level::Warn {
                line::put(fields, true, "user", &self.member.map(|(_, user)| user).into());
                line::put(fields, true, "account", &self.account.into());
            }
            line::put(fields, true, "request", &self.number.into());
        });
        Some((Saved::Credential(saved), row, key, line))
    }
}
