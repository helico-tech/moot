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

/// Redirect problems are unnumbered. Validate the saved words again before rendering a problem or repeat.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProviderFailure {
    step: String,
    reason: String,
    status: Option<i64>,
}

impl ProviderFailure {
    pub(super) fn record(&self) -> Option<Record> {
        let step = ["discovery", "answer", "token", "id_token"].into_iter().find(|word| *word == self.step)?;
        let reason = [
            "timeout",
            "tls",
            "connect",
            "too_large",
            "other",
            "status",
            "wrong_issuer",
            "no_answer_of_one",
            "own_address",
            "no_code",
            "no_token_endpoint",
            "missing",
            "wrong_subject",
            "expired",
            "wrong_audience",
            "wrong_nonce",
            "bad_signature",
        ]
        .into_iter()
        .chain(crate::oidc::CODES)
        .find(|word| *word == self.reason)?;
        if self.status.is_some_and(|s| !(100..=599).contains(&s)) {
            return None;
        }
        Some(event::auth::provider_failed { step, reason, status: self.status, cause: None }.into())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Refusal {
    with: String,
    reason: String,
}

impl Refusal {
    pub(super) fn record(&self) -> Option<Record> {
        let with = ["provider", "passkey"].into_iter().find(|word| *word == self.with)?;
        let reason = [
            "late",
            "cancelled",
            "other",
            "stale",
            "taken",
            "unknown",
            "another_address",
            "another_challenge",
            "nobody_confirmed",
            "used_before",
            "does_not_fit",
            "no_passkey",
            "long_id",
        ]
        .into_iter()
        .find(|word| *word == self.reason)?;
        Some(event::auth::not_signed_in { with, reason }.into())
    }
}

pub enum AuthFailure {
    Provider(event::auth::provider_failed),
    Refused(event::auth::not_signed_in),
}

impl AuthFailure {
    pub(crate) fn observation(
        self,
        now: Time,
        levels: Levels,
        call: Option<&CredentialCall>,
    ) -> Option<(Saved, &'static line::Row, String, Option<String>)> {
        let (saved, record) = match self {
            Self::Provider(event) => {
                let saved =
                    ProviderFailure { step: event.step.into(), reason: event.reason.into(), status: event.status };
                let record = saved.record()?;
                (Saved::Provider(saved), record)
            }
            Self::Refused(event) => {
                let saved = Refusal { with: event.with.into(), reason: event.reason.into() };
                let record = saved.record()?;
                (Saved::Refusal(saved), record)
            }
        };
        let row = record.row;
        let key = row.key(&record.fields);
        Some((saved, row, key, record.json(now, levels, |fields| context(fields, call))))
    }
}

impl event::auth::provider_works_again {
    pub fn line(self, now: Time, levels: Levels) -> Option<String> {
        Record::from(self).json(now, levels, |_| {})
    }
}

impl event::auth::signed_in {
    pub fn line(self, now: Time, levels: Levels, call: Option<&CredentialCall>) -> Option<String> {
        Record::from(self).json(now, levels, |fields| context(fields, call))
    }
}

fn context(fields: &mut String, call: Option<&CredentialCall>) {
    if let Some(call) = call {
        line::put(fields, true, "op", &call.op.into());
        line::put(fields, true, "via", &via(call.how).into());
        line::put(fields, true, "request", &call.number.into());
    }
}
