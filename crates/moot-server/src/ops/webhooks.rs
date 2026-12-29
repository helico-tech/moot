//! Workspace transactions for webhook administration. Delivery stops only after a committed deletion.
use crate::access::ADMINS;
use crate::identity::Caller;
use crate::preview::Asked;
use crate::store::{self, Actor, Out, Sent, Transaction};
use crate::{membership, text};
use moot_api::{DeleteWebhook, EventBody, List, Role, Time, UserRef, Webhook, WebhookKind};

/// How many a workspace can have.
pub(crate) const MOST: u32 = 50;

/// The id of whoever asks, when they are still an admin: that can have changed since they were let in.
pub(crate) fn may(tx: &Transaction, caller: &Caller, now: Time) -> store::Result<i64> {
    let caller = store::rights(tx, caller, now)?;
    if caller.role == Role::Member { Err(caller.refusal(ADMINS).into()) } else { Ok(caller.id) }
}

pub fn list(tx: &Transaction, caller: &Caller, now: Time) -> store::Result<List<Webhook>> {
    may(tx, caller, now)?;
    let mut items = store::webhooks(tx)?;
    for one in &mut items {
        if one.kind == WebhookKind::Outgoing {
            one.waiting = store::waiting_for(tx, one.id)?;
        }
    }
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub fn ask_delete(tx: &Transaction, caller: &Caller, input: DeleteWebhook, now: Time) -> store::Result<Asked> {
    let me = may(tx, caller, now)?;
    let webhook = store::webhook(tx, input.webhook_id)?;
    let goes = match (webhook.channel_id, webhook.host) {
        // An admin sees no more of a private channel than anybody else.
        (Some(channel), _) if !store::can_read(tx, channel, me)? => "into a private channel".into(),
        (Some(channel), _) => format!("into {}", membership::called(tx, channel)?),
        (None, host) => format!("to {}", host.unwrap_or_default()),
    };
    let line = format!("{}, {goes}", text::quoted(&webhook.name));
    Asked::new(input, Some(vec![line]))
}

pub fn delete(tx: &Transaction, out: &mut Out, caller: &Caller, id: i64, actor: Actor, now: Time) -> store::Result<()> {
    may(tx, caller, now)?;
    let webhook = store::webhook(tx, id)?;
    store::remove_webhook(tx, id)?;
    let change = actor.on("webhook", id);
    out.note(match webhook.channel_id {
        Some(channel) => change.in_channel(channel),
        None => change,
    });
    let Some(bot) = webhook.user_id else { return Ok(()) };
    store::leave_channels(tx, bot)?;
    if !store::is_deactivated(tx, bot)? {
        store::deactivate(tx, bot, now)?;
        let user = store::user(tx, &UserRef::Id(bot))?;
        out.events.push(Sent::to_everyone(EventBody::UserDeactivated { user }));
    }
    Ok(())
}
