//! Only a verified incoming request or a committed outgoing decision supplies these fields.
use super::{Levels, Number, Record, Row, Saved, Time, event::hook, line};
use crate::webhook_protocol::RETRY_SECONDS;
use moot_api::ErrorCode;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookAnswer {
    Status(u16),
    NotAllowed,
    BrokenKey,
    Timeout,
    Other,
}

impl WebhookAnswer {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Status(_) => "status",
            Self::NotAllowed => "not_allowed",
            Self::BrokenKey => "broken_key",
            Self::Timeout => "timeout",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum WebhookEvent {
    Sent { seq: i64, ms: i64 },
    Failed { seq: i64, answer: WebhookAnswer, tries: u32 },
    WorksAgain { tries: i64, waiting: Option<i64> },
    Busy { deliveries: u32 },
    Stopped,
    Refused(ErrorCode),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedWebhook {
    workspace: i64,
    webhook: i64,
    incoming: bool,
    detail: WebhookEvent,
}

impl SavedWebhook {
    pub(super) fn record(&self) -> Option<Record> {
        let Self { workspace, webhook, incoming, detail } = *self;
        let valid = |n| (1..=9_007_199_254_740_991).contains(&n);
        if !valid(workspace) || !valid(webhook) {
            return None;
        }
        let mut record: Record = match detail {
            WebhookEvent::Sent { seq, ms } if !incoming && valid(seq) && ms >= 0 => {
                hook::sent { workspace, webhook, seq, ms: ms as f64 }.into()
            }
            WebhookEvent::Failed { seq, answer, tries } if !incoming && valid(seq) && tries > 0 => {
                let status = match answer {
                    WebhookAnswer::Status(code @ (100..=199 | 300..=599)) => Some(code.into()),
                    WebhookAnswer::Status(_) => return None,
                    _ => None,
                };
                let delay = RETRY_SECONDS[(tries as usize - 1).min(RETRY_SECONDS.len() - 1)];
                hook::failed {
                    workspace,
                    webhook,
                    seq: Some(seq),
                    reason: answer.reason(),
                    status,
                    cause: None,
                    tries: tries.into(),
                    again_seconds: delay as i64,
                }
                .into()
            }
            WebhookEvent::WorksAgain { tries, waiting }
                if valid(tries) && waiting.is_none_or(|n| n >= 0) && (!incoming || waiting == Some(0)) =>
            {
                hook::works_again { workspace, webhook, tries, waiting }.into()
            }
            WebhookEvent::Busy { deliveries } if deliveries > 200 => {
                let way = if incoming { "incoming" } else { "outgoing" };
                hook::busy { workspace, webhook, way, deliveries: deliveries.into(), minutes: 10 }.into()
            }
            WebhookEvent::Stopped if !incoming => {
                hook::stopped { workspace, webhook: Some(webhook), reason: "not_admin", cause: None }.into()
            }
            WebhookEvent::Refused(code) if incoming && code.status() < 500 => {
                hook::refused { workspace, webhook, code: code.word() }.into()
            }
            _ => return None,
        };
        if incoming {
            record.fields.push(("op", "/{workspace}/hooks/{token}".into()));
        }
        Some(record)
    }
}

impl WebhookEvent {
    pub(crate) fn observation(
        self,
        workspace: i64,
        webhook: i64,
        number: Option<Number>,
        now: Time,
        levels: Levels,
    ) -> Option<(Saved, &'static Row, String, Option<String>)> {
        let saved = SavedWebhook { workspace, webhook, incoming: number.is_some(), detail: self };
        let record = saved.record()?;
        let row = record.row;
        let key = row.key(&record.fields);
        let line = record.json(now, levels, |fields| {
            if let Some(number) = number {
                line::put(fields, true, "via", &"hook".into());
                line::put(fields, true, "request", &number.into());
            }
        });
        Some((Saved::Webhook(saved), row, key, line))
    }
}
