//! The same transactions on native SQLite and in a local Durable Object. No HTTP sender.
use moot_api::{ChannelKind, ErrorCode, EventBody, Role, Time, WebhookKind};

use crate::store::{self, Due, Error, NewUser, Out, Result, Sent, Transaction, Way, events, webhooks::webhook_queues};

const HASH: [u8; 32] = [7; 32];
const URL: &str = "https://hooks.example/not-a-real-token";
const KEY: &str = "not-a-real-key";
const INCOMING: i64 = 1;
const OUTGOING: i64 = 2;

pub fn run(tx: &Transaction, out: &mut Out, step: &str) -> Result<bool> {
    match step {
        "create" => create(tx),
        "fail" => fail(tx),
        "retry" => retry(tx),
        "cleanup" => cleanup(tx, out),
        "gaps" => gaps(tx),
        "delete" => delete(tx),
        _ => Ok(false),
    }
}

fn everyone(tx: &Transaction, at: i64) -> Result<()> {
    let body = EventBody::WorkspaceUpdated { workspace: store::workspace(tx)? };
    events::add_event(tx, &Sent::to_everyone(body), Time(at))?;
    Ok(())
}

fn read_update(tx: &Transaction, at: i64) -> Result<()> {
    let body = EventBody::ReadUpdated { membership: store::membership(tx, 1, 1)? };
    events::add_event(tx, &Sent { channel_id: None, user_id: Some(1), body }, Time(at))?;
    Ok(())
}

fn create(tx: &Transaction) -> Result<bool> {
    let admin = NewUser { account: Some([1; 16]), handle: "ada", name: "Ada", role: Role::Admin };
    let bot = NewUser { account: None, handle: "alerts", name: "Alerts", role: Role::Member };
    let maker = store::add_user(tx, &admin, Time(0))?;
    let user_id = store::add_user(tx, &bot, Time(0))?;
    let general = store::add_channel(tx, ChannelKind::Public, "general", "", maker, Time(0))?;
    let private = store::add_channel(tx, ChannelKind::Private, "plans", "", maker, Time(0))?;
    let dm = store::add_dm(tx, "1-2", maker, Time(0))?;
    // The maker can see all three channels. That must not widen the outgoing audience.
    for channel in [general, private, dm] {
        store::add_member(tx, channel, maker, Time(0))?;
    }
    store::add_member(tx, general, user_id, Time(0))?;
    store::add_member(tx, dm, user_id, Time(0))?;
    store::set_place(tx, 42, "team")?;
    store::name_workspace(tx, "Team", general, Time(0))?;
    everyone(tx, 1)?;
    let way = Way::Incoming { channel_id: general, user_id, hash: &HASH };
    let incoming = store::add_webhook(tx, "Alerts", way, maker, Time(1))?;
    let outgoing = store::add_webhook(tx, "Reader", Way::Outgoing { url: URL, secret: KEY }, maker, Time(1))?;
    if !matches!(store::next_for(tx, OUTGOING, 0)?, Due::Nothing { seq: 1 }) {
        return Ok(false);
    }

    // Only the public message (5) and the update for everyone (6) belong to the webhook.
    read_update(tx, 2)?;
    for (at, channel, text) in [(3, private, "Private"), (4, dm, "Direct"), (5, general, "Public")] {
        let id = store::add_message(tx, channel, maker, text, None, None, Time(at))?;
        let body = EventBody::MessageCreated { message: store::message(tx, id)?, thread: None };
        events::add_event(tx, &Sent { channel_id: Some(channel), user_id: None, body }, Time(at))?;
    }
    everyone(tx, 6)?;
    Ok(incoming.kind == WebhookKind::Incoming
        && incoming.host.is_none()
        && outgoing.kind == WebhookKind::Outgoing
        && outgoing.host.as_deref() == Some("hooks.example")
        && store::webhooks(tx)? == [incoming, outgoing]
        && store::outgoing(tx)? == [OUTGOING]
        && store::waiting_for(tx, OUTGOING)? == 2)
}

fn fail(tx: &Transaction) -> Result<bool> {
    let Some(hook) = store::webhook_behind(tx, &HASH)? else { return Ok(false) };
    if (hook.id, hook.channel_id, hook.user_id, hook.is_in) != (INCOMING, 1, 2, true)
        || store::webhook_behind(tx, &[0; 32])?.is_some()
        || !store::is_bot_of_webhook(tx, hook.user_id)?
    {
        return Ok(false);
    }
    let Due::Send(first) = store::next_for(tx, OUTGOING, 1)? else { return Ok(false) };
    store::webhook_failed(tx, INCOMING, Time(7), "invalid")?;
    store::webhook_failed(tx, OUTGOING, Time(7), "timeout")?;
    let queues = webhook_queues(tx)?;
    Ok(first.seq == 5
        && !first.missed
        && first.workspace.id == 42
        && first.maker == Some([1; 16])
        && first.url == URL
        && first.secret == KEY
        && first.channel.is_some_and(|c| c.name.as_deref() == Some("general"))
        && first.user.is_some_and(|u| u.handle == "ada")
        && queues.len() == 2
        && queues.iter().all(|q| q.failing)
        && queues[0].waiting == 0
        && queues[0].oldest.is_none()
        && queues[1].id == OUTGOING
        && queues[1].waiting == 2
        && queues[1].oldest == Some(Time(5)))
}

fn retry(tx: &Transaction) -> Result<bool> {
    let Due::Send(retry) = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
    let Some(page) = store::events_after(tx, 1, 4, 1)? else { return Ok(false) };
    store::webhook_failed(tx, OUTGOING, Time(8), "timeout")?;
    if retry.seq != 5
        || page.frames != [(5, retry.event)]
        || retry.missed
        || store::delivered(tx, INCOMING, Time(9), None)? != Some((1, 0))
        || store::delivered(tx, OUTGOING, Time(9), Some(5))? != Some((2, 1))
    {
        return Ok(false);
    }
    let recovered = store::webhook(tx, OUTGOING)?;
    let Due::Send(next) = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
    store::set_role(tx, 1, Role::Member)?;
    let stopped = store::webhook_behind(tx, &HASH)?.is_none()
        && matches!(store::next_for(tx, OUTGOING, 0)?, Due::Stopped { seq: 6 });
    store::set_role(tx, 1, Role::Admin)?;
    Ok(stopped
        && next.seq == 6
        && !next.missed
        && next.channel.is_none()
        && next.user.is_none()
        && recovered.failed_at == Some(Time(8))
        && recovered.reason.as_deref() == Some("timeout")
        && recovered.arrived_at == Some(Time(9))
        && webhook_queues(tx)?.iter().all(|q| !q.failing))
}

fn cleanup(tx: &Transaction, out: &mut Out) -> Result<bool> {
    // The slow delivery of 6 cannot undo the cleanup, or clear the gap before 8.
    read_update(tx, 7)?;
    everyone(tx, 8)?;
    everyone(tx, 9)?;
    let removed = events::remove_old_events(tx, out, Time(30 * 86_400_000 + 7))?;
    store::delivered(tx, OUTGOING, Time(10), Some(6))?;
    let Due::Send(next) = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
    store::webhook_failed(tx, OUTGOING, Time(11), "timeout")?;
    Ok(removed == 7
        && out.lost == [(42, OUTGOING, Some(1))]
        && next.seq == 8
        && next.missed
        && !store::passed_over(tx, OUTGOING, 6, false)?
        && store::waiting_for(tx, OUTGOING)? == 2)
}

fn gaps(tx: &Transaction) -> Result<bool> {
    let Due::Send(retry) = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
    if !retry.missed || retry.seq != 8 || store::delivered(tx, OUTGOING, Time(12), Some(8))? != Some((1, 1)) {
        return Ok(false);
    }
    let Due::Send(next) = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
    if next.seq != 9
        || next.missed
        || !store::passed_over(tx, OUTGOING, 9, false)?
        || !matches!(store::next_for(tx, OUTGOING, 0)?, Due::Nothing { seq: 9 })
    {
        return Ok(false);
    }
    // A restored copy can put the cursor before or after the retained events.
    for cursor in [0, 10] {
        store::passed_over(tx, OUTGOING, cursor, true)?;
        let Due::Reset { seq, lost } = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
        if seq != 7 || lost != (cursor == 0) || !store::passed_over(tx, OUTGOING, seq, true)? {
            return Ok(false);
        }
    }
    Ok(matches!(store::next_for(tx, OUTGOING, 0)?, Due::Send(d) if d.seq == 8 && d.missed))
}

fn delete(tx: &Transaction) -> Result<bool> {
    store::leave_channels(tx, 2)?;
    if store::webhook_behind(tx, &HASH)?.is_none_or(|h| h.is_in) || store::member(tx, 3, 2)?.is_none() {
        return Ok(false);
    }
    store::deactivate(tx, 2, Time(13))?;
    if store::webhook_behind(tx, &HASH)?.is_some() {
        return Ok(false);
    }
    store::reactivate(tx, 2)?;
    store::remove_webhook(tx, INCOMING)?;
    store::remove_webhook(tx, OUTGOING)?;
    let new = store::add_webhook(tx, "New", Way::Outgoing { url: URL, secret: KEY }, 1, Time(14))?;
    store::webhook_failed(tx, OUTGOING, Time(15), "timeout")?;
    Ok(store::webhook_behind(tx, &HASH)?.is_none()
        && !store::is_bot_of_webhook(tx, 2)?
        && new.id > OUTGOING
        && store::webhooks(tx)? == [new]
        && matches!(store::webhook(tx, INCOMING), Err(Error::Api(e)) if e.code == ErrorCode::NotFound)
        && matches!(store::next_for(tx, OUTGOING, 0)?, Due::Gone))
}

#[cfg(test)]
#[tokio::test]
async fn webhook_queries_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    for step in ["create", "fail", "retry", "cleanup", "gaps", "delete"] {
        let db =
            store::Store::open(&dir.path().join("moot.db"), store::Kind::Workspace, crate::Clock::default()).unwrap();
        assert!(db.write(move |tx, out| run(tx, out, step)).await.unwrap(), "{step}");
    }
}
