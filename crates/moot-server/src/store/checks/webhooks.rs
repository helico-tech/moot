//! The same transactions on native SQLite and in a local Durable Object. No HTTP sender.
use moot_api::{
    ChannelKind, ChannelRef, CreateWebhook, ErrorCode, EventBody, May, Role, Time, UserKind, UserRef, WebhookKind,
};
use serde_json::json;

use crate::identity::{Asks, Caller, Key};
use crate::secrets;
use crate::store::{self, Due, Error, NewUser, Out, Result, Sent, Transaction, Way, events, webhooks::webhook_queues};
use crate::webhook_protocol::{incoming, outgoing};
use crate::webhooks::{self, Bot, Wanted};

const HASH: [u8; 32] = [7; 32];
const URL: &str = "https://hooks.example/not-a-real-token";
const KEY: &str = "whsec_not/a/real/key/not/a/real/key/not/a/real/00=";
const INCOMING: i64 = 1;
const OUTGOING: i64 = 2;

/// The private receiver accepts exactly this synthetic destination. Never connect to it.
#[cfg(target_arch = "wasm32")]
pub fn synthetic(hook: webhooks::Outgoing) -> Result<webhooks::CheckedOutgoing> {
    if hook.url().as_str() != "https://hooks.example/receive" {
        return Err(crate::input::invalid("Only the local test receiver is available.").at("url").into());
    }
    Ok(webhooks::CheckedOutgoing(hook))
}

pub fn run(tx: &Transaction, out: &mut Out, step: &str) -> Result<bool> {
    match step {
        "create" => create(tx),
        "rights" => rights(tx, out),
        "preview" => preview(tx, out),
        "incoming-create" => incoming_create(tx, out),
        "incoming-saved" => incoming_saved(tx),
        "full" => full(tx, out),
        "protocol" => protocol(tx),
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
    for (at, channel, text) in [(3, private, "Private"), (4, dm, "Direct"), (5, general, "Public 🚲")] {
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

/// Admission and the preview succeeded, but the key changed before the transaction that uses it.
fn rights(tx: &Transaction, out: &mut Out) -> Result<bool> {
    let now = Time(7);
    let token = store::NewToken {
        user_id: 1,
        name: "check",
        hash: &[9; 32],
        may: May::Manage,
        manage_until: Some(Time(10)),
        created_by: 1,
    };
    let id = store::add_token(tx, &token, now)?;
    let asks = Asks { account: None, caller: store::token_caller(tx, 42, None, token.hash, now)? };
    let caller = asks.caller()?;
    let actor = asks.actor("webhook.delete", moot_api::Noting::Always, None)?;
    let input = moot_api::DeleteWebhook { webhook_id: INCOMING, sure: false };
    webhooks::ask_delete(tx, caller, input.clone(), now)?;
    let create = creation(ChannelRef::Id(1));
    hook(create.clone())?.ask_create(tx, caller, now)?;
    store::forget_manage(tx, caller.id)?;
    let forbidden = |e| matches!(e, Error::Api(e) if e.code == ErrorCode::Forbidden);
    if !refused(tx, out, &asks, create, ErrorCode::Forbidden)?
        || !webhooks::list(tx, caller, now).is_err_and(forbidden)
        || !webhooks::ask_delete(tx, caller, input, now).is_err_and(forbidden)
        || !webhooks::delete(tx, out, caller, INCOMING, actor, now).is_err_and(forbidden)
    {
        return Ok(false);
    }
    store::remove_token(tx, id)?;
    let deleted = webhooks::delete(tx, out, caller, INCOMING, actor, now);
    Ok(matches!(deleted, Err(Error::Api(e)) if e.code == ErrorCode::Unauthorized)
        && out.events.is_empty()
        && out.action.is_none()
        && store::webhook_behind(tx, &HASH)?.is_some())
}

// These are direct workspace transaction checks, not an approval or a request dispatcher.
fn maker() -> Asks {
    let caller = Caller::new(1, 42, Role::Admin, Key::Session(1), May::Manage, None);
    Asks { account: None, caller: Some(caller) }
}

fn creation(channel: ChannelRef) -> CreateWebhook {
    CreateWebhook {
        kind: WebhookKind::Incoming,
        name: Some("  Alerts  ".into()),
        channel: Some(channel),
        url: None,
        question: None,
    }
}

fn hook(input: CreateWebhook) -> Result<webhooks::Incoming> {
    match webhooks::wanted(input)? {
        Wanted::Incoming(hook) => Ok(hook),
        Wanted::Outgoing(_) => Err(crate::input::invalid("Expected an incoming webhook.").into()),
    }
}

fn refused(tx: &Transaction, out: &mut Out, asks: &Asks, input: CreateWebhook, code: ErrorCode) -> Result<bool> {
    let caller = asks.caller()?;
    let actor = asks.actor("webhook.create", moot_api::Noting::Always, None)?;
    let bot = Bot { accounts: &store::Handles::default(), hash: &[8; 32] };
    let failed = |error| matches!(error, Error::Api(e) if e.code == code);
    Ok(hook(input.clone())?.ask_create(tx, caller, Time(7)).is_err_and(failed)
        && hook(input)?.create(tx, out, caller, actor, Time(7), bot).is_err_and(failed)
        && out.events.is_empty()
        && out.action.is_none())
}

fn preview(tx: &Transaction, out: &mut Out) -> Result<bool> {
    let asks = maker();
    let now = Time(7);
    let input = creation(ChannelRef::Name("#Plans".into()));
    let asked = hook(input.clone())?.ask_create(tx, asks.caller()?, now)?;
    if asked.seen() != ["“Alerts”, into #plans"]
        || asked.input != json!({"kind":"incoming", "name":"Alerts", "channel":2, "url":null, "question":null})
        || asked.already.is_some()
        || !refused(tx, out, &asks, creation(ChannelRef::Id(3)), ErrorCode::Invalid)?
    {
        return Ok(false);
    }
    let target: CreateWebhook = serde_json::from_value(asked.input)?;
    store::set_role(tx, 1, Role::Member)?;
    if !refused(tx, out, &asks, target.clone(), ErrorCode::Forbidden)? {
        return Ok(false);
    }
    store::set_role(tx, 1, Role::Admin)?;
    store::archive(tx, 2, Some(now))?;
    if !refused(tx, out, &asks, target.clone(), ErrorCode::Conflict)? {
        return Ok(false);
    }
    store::archive(tx, 2, None)?;
    store::remove_member(tx, 2, 1)?;
    let public = store::add_channel(tx, ChannelKind::Public, "builds", "", 1, now)?;
    if !refused(tx, out, &asks, target, ErrorCode::NotFound)?
        || !refused(tx, out, &asks, input.clone(), ErrorCode::NotFound)?
        || !refused(tx, out, &asks, creation(ChannelRef::Id(public)), ErrorCode::Forbidden)?
    {
        return Ok(false);
    }
    store::add_member(tx, 2, 1, now)?;
    // Parsing is not permission to preview, store or send to an outgoing destination.
    let address = |url: &str| CreateWebhook {
        kind: WebhookKind::Outgoing,
        channel: None,
        name: None,
        url: Some(url.into()),
        question: None,
    };
    let Wanted::Outgoing(parsed) = webhooks::wanted(address(" https://Hooks.Example/path "))? else { return Ok(false) };
    Ok(parsed.url().as_str() == "https://hooks.example/path"
        && webhooks::wanted(address("file:///no")).is_err_and(|e| e.field.as_deref() == Some("url"))
        && webhooks::wanted(CreateWebhook { url: Some(URL.into()), ..input })
            .is_err_and(|e| e.field.as_deref() == Some("url"))
        && webhooks::post_url(None, "team").is_err()
        && store::webhooks(tx)?.len() == 2
        && store::newest_seq(tx)? == 6)
}

fn incoming_create(tx: &Transaction, out: &mut Out) -> Result<bool> {
    let asks = maker();
    let caller = asks.caller()?;
    let actor = asks.actor("webhook.create", moot_api::Noting::Always, None)?;
    let mut accounts = store::Handles::default();
    // The local bot owns alerts. Another account and a retired handle take the next two.
    accounts.of.insert([2; 16], "alerts-2".into());
    accounts.kept.insert("alerts-3".into());
    let (url, hash) = webhooks::post_url(Some("https://chat.example"), "team")?;
    let Some(token) = url.strip_prefix("https://chat.example/team/hooks/") else { return Ok(false) };
    let now = Time(8);
    let asked = hook(creation(ChannelRef::Name("#plans".into())))?.ask_create(tx, caller, now)?;
    let bot = Bot { accounts: &accounts, hash: &hash };
    let made = hook(serde_json::from_value(asked.input)?)?.create(tx, out, caller, actor, now, bot)?;
    let Some(saved) = store::webhook_behind(tx, &secrets::hash(token))? else { return Ok(false) };
    let public = webhooks::list(tx, caller, now)?;
    Ok(secrets::is_secret(token)
        && saved.id == 3
        && saved.is_in
        && saved.user_id == 3
        && saved.channel_id == 2
        && made.id == saved.id
        && made.created_by == 1
        && made.created_at == now
        && made.name == "Alerts"
        && made.waiting == 0
        && made.last_hour == 0
        && made.failed_at.is_none()
        && made.arrived_at.is_none()
        && made.reason.is_none()
        && made.host.is_none()
        && public.items.last() == Some(&made)
        && !serde_json::to_string(&public)?.contains(token))
}

fn incoming_saved(tx: &Transaction) -> Result<bool> {
    let bot = store::user(tx, &UserRef::Id(3))?;
    let log = store::actions(tx, Some(1), None, 0, 2, Time(8))?;
    let [action] = log.as_slice() else { return Ok(false) };
    let Some(page) = store::events_after(tx, 3, 6, 4)? else { return Ok(false) };
    let types = page
        .frames
        .iter()
        .map(|(_, frame)| serde_json::from_str::<serde_json::Value>(frame).map(|event| event["type"].clone()))
        .collect::<serde_json::Result<Vec<_>>>()?;
    Ok(bot.handle == "alerts-4"
        && bot.kind == UserKind::Bot
        && bot.role == Role::Member
        && store::is_bot_of_webhook(tx, bot.id)?
        && store::member(tx, 2, bot.id)?.is_some()
        && action.op == "webhook.create"
        && action.by_id == Some(1)
        && action.key == "session"
        && action.on == "webhook"
        && action.target_id == Some(3)
        && action.channel_id == Some(2)
        && types == ["user.created", "member.joined", "read.updated"]
        && store::events_after(tx, 2, 6, 4)?.is_some_and(|p| p.frames.len() == 1)
        && tx.query_row(
            "SELECT length(hash) = 32 AND secret IS NULL AND url IS NULL FROM webhooks WHERE id = 3",
            [],
            |r| r.get::<_, bool>(0),
        )?)
}

fn full(tx: &Transaction, out: &mut Out) -> Result<bool> {
    let asks = maker();
    let input = creation(ChannelRef::Id(1));
    hook(input.clone())?.ask_create(tx, asks.caller()?, Time(9))?;
    for i in 3..webhooks::MOST {
        let way = Way::Incoming { channel_id: 1, user_id: 2, hash: &[100 + i as u8; 32] };
        store::add_webhook(tx, "Fixture", way, 1, Time(9))?;
    }
    Ok(refused(tx, out, &asks, input, ErrorCode::Conflict)? && !store::is_handle_taken(tx, "alerts-2", None)?)
}

fn protocol(tx: &Transaction) -> Result<bool> {
    let Some(hook) = store::webhook_behind(tx, &HASH)? else { return Ok(false) };
    for wrong in [b"".as_slice(), b"\xff", b"{", b"[]", b"{}", br#"{"text":7}"#] {
        let Err(e) = incoming(42, hook, wrong) else { return Ok(false) };
        if e.code != ErrorCode::Invalid || e.field.as_deref() != Some("text") {
            return Ok(false);
        }
    }
    let body = br#"{"text":"<https://ci.example|Build> &amp; test", "nonce":"retry", "username":"ada",
                   "channel":2, "thread_id":1, "file_ids":[1]}"#;
    let (bot, input) = incoming(42, hook, body)?;
    let long = serde_json::json!({"text": "é".repeat(8001), "nonce": 7}).to_string();
    let (_, cut) = incoming(42, hook, long.as_bytes())?;
    let Due::Send(mut event) = store::next_for(tx, OUTGOING, 0)? else { return Ok(false) };
    event.secret = "whsec_no key".into();
    Ok(bot.is_bot
        && bot.id == hook.user_id
        && bot.workspace == 42
        && bot.role == Role::Member
        && bot.person == Role::Member
        && bot.token() == Some(0)
        && bot.may == May::Write
        && matches!(input.channel, ChannelRef::Id(1))
        && input.thread_id.is_none()
        && input.file_ids.is_empty()
        && input.text == "[Build](https://ci.example) & test"
        && input.nonce.as_deref() == Some("retry")
        && cut.nonce.is_none()
        && cut.text == "é".repeat(7999) + "…"
        && matches!(outgoing(OUTGOING, *event, "https://moot.example", Time(10)), Err("broken_key")))
}

/// The local receiver checks the exact bytes with an independent implementation.
#[cfg(target_arch = "wasm32")]
pub fn signed_post(tx: &Transaction, now: Time) -> Result<String> {
    let Due::Send(event) = store::next_for(tx, OUTGOING, 0)? else { return Err(Error::Value) };
    let post = outgoing(OUTGOING, *event, "https://moot.example", now).map_err(|_| Error::Value)?;
    Ok(serde_json::to_string(&(post.headers, post.body))?)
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
    let Some(hook) = store::webhook_behind(tx, &HASH)? else { return Ok(false) };
    if hook.is_in
        || store::member(tx, 3, 2)?.is_none()
        || !matches!(incoming(42, hook, br#"{"text":"hello"}"#), Err(e) if e.code == ErrorCode::Forbidden)
        || !matches!(incoming(42, hook, b"{}"), Err(e) if e.code == ErrorCode::Invalid)
    {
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

#[cfg(all(test, not(target_arch = "wasm32")))]
#[tokio::test]
async fn webhook_queries_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    for step in ["create", "rights", "protocol", "fail", "retry", "cleanup", "gaps", "delete"] {
        let db =
            store::Store::open(&dir.path().join("moot.db"), store::Kind::Workspace, crate::Clock::default()).unwrap();
        assert!(db.write(move |tx, out| run(tx, out, step)).await.unwrap(), "{step}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[tokio::test]
async fn webhook_creation_rechecks_and_commits_together() {
    let dir = tempfile::tempdir().unwrap();
    for step in ["create", "preview", "incoming-create", "incoming-saved", "full"] {
        let db =
            store::Store::open(&dir.path().join("moot.db"), store::Kind::Workspace, crate::Clock::default()).unwrap();
        assert!(db.write(move |tx, out| run(tx, out, step)).await.unwrap(), "{step}");
    }
}

/// The address group is Server-wide. A valid hook spends only its own Workspace allowance.
#[cfg(target_arch = "wasm32")]
pub fn limits(db: &store::Store, resumed: bool) -> Result<()> {
    use crate::identity::address_group;
    use moot_api::Limit;
    use store::{AddressLimit, Kind};

    let wrong = |host, at| {
        let address = address_group([0x2001, 0xdb8, 0, 0, 0, 0, 0, host].into());
        db.charge_address(AddressLimit::WrongWebhook, address, at)
    };
    let known = |hook, at| db.charge_hook(42, hook, at);
    let server = db.kind() == Kind::Server;
    let limit = if server { Limit::Others } else { Limit::Hook };
    let take = |at| if server { wrong(if resumed { 2 } else { 1 }, at) } else { known(1, at) };
    let refused = |at| matches!(take(Time(at)), Err(Error::Api(e)) if e.code == ErrorCode::RateLimited && e.retry_after == Some(1));
    if !resumed {
        let at = Time(120_000);
        for _ in 0..limit.size() {
            take(at)?;
        }
        if !refused(at.0) {
            return Err(Error::Value);
        }
        if server {
            if !matches!(known(1, at), Err(Error::WrongSchema)) {
                return Err(Error::Value);
            }
            let group = address_group([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1].into());
            for kind in
                [AddressLimit::Anonymous, AddressLimit::WrongToken, AddressLimit::WrongSession, AddressLimit::WrongSite]
            {
                db.charge_address(kind, group, at)?;
            }
            db.charge_address(AddressLimit::WrongWebhook, [192, 0, 2, 1].into(), at)?;
        } else {
            if !matches!(wrong(1, at), Err(Error::WrongSchema)) {
                return Err(Error::Value);
            }
            known(2, at)?;
        }
    } else {
        // Eviction and a clock reversal must not forgive the debt or extend the wait.
        let refill = limit.every().as_millis() as i64;
        if !refused(0) || !refused(refill - 1) || take(Time(refill)).is_err() || !refused(refill) {
            return Err(Error::Value);
        }
        let table = if server { "address_buckets" } else { "rate_buckets" };
        db.write(
            |tx, _| {
                tx.execute(
                    &format!(
                        "CREATE TRIGGER no_rewrite BEFORE UPDATE ON {table}
                    WHEN OLD.full_at = NEW.full_at AND OLD.charged_at = NEW.charged_at
                    BEGIN SELECT RAISE(ABORT, 'unchanged bucket'); END"
                    ),
                    [],
                )?;
                Ok(())
            },
            |_| {},
        )?;
        // A refusal one millisecond short of the refill must not undo elapsed time on reversal.
        let partial = |at, attempt: &dyn Fn(Time) -> Result<()>| -> Result<()> {
            for now in [at, at, 0, 0] {
                if !matches!(attempt(Time(now)), Err(Error::Api(e)) if e.code == ErrorCode::RateLimited && e.retry_after == Some(1))
                {
                    return Err(Error::Value);
                }
            }
            attempt(Time(1))
        };
        partial(2 * refill - 1, &take)?;
        if !server {
            use crate::identity::{Caller, Key};
            let caller = Caller::new(1, 42, moot_api::Role::Owner, Key::Session(1), moot_api::May::Manage, None);
            let make = |at| db.write(|tx, _| tx.charge_makes(&caller, at), |_| {});
            for _ in 0..Limit::Makes.size() {
                make(Time(120_000))?;
            }
            partial(120_000 + Limit::Makes.every().as_millis() as i64 - 1, &make)?;
        }
    }
    Ok(())
}
