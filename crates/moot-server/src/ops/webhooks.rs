//! Workspace transactions for webhook administration. Delivery stops only after a committed deletion.
use crate::access::ADMINS;
use crate::identity::Caller;
use crate::input::invalid;
use crate::preview::Asked;
use crate::store::{self, Actor, Handles, NewUser, Out, Sent, Transaction, Way};
use crate::{chat, membership, secrets, text};
use moot_api::{
    ApiError, ChannelRef, CreateWebhook, DeleteWebhook, ErrorCode, EventBody, List, Role, Time, UserRef, Webhook,
    WebhookKind,
};
use url::Url;

/// How many a workspace can have.
pub const MOST: u32 = 50;

/// The id of whoever asks, when they are still an admin: that can have changed since they were let in.
fn may(tx: &Transaction, caller: &Caller, now: Time) -> store::Result<i64> {
    let caller = store::rights(tx, caller, now)?;
    if caller.role == Role::Member { Err(caller.refusal(ADMINS).into()) } else { Ok(caller.id) }
}

/// Valid input alone does not authorize an outgoing destination.
pub enum Wanted {
    Incoming(Incoming),
    Outgoing(Outgoing),
}

pub struct Incoming {
    name: String,
    channel: ChannelRef,
    question: Option<String>,
}

pub struct Outgoing {
    name: String,
    url: Url,
    host: String,
    input: CreateWebhook,
}

impl Outgoing {
    pub fn url(&self) -> &Url {
        &self.url
    }
}

/// The host must check this exact destination before both preview and creation.
/// No request or Worker binding can construct it from serialized input.
pub struct CheckedOutgoing(pub(crate) Outgoing);

pub fn wanted(input: CreateWebhook) -> Result<Wanted, ApiError> {
    let name = input.name.as_deref().map(text::name).transpose().map_err(|e| e.at("name"))?;
    match input.kind {
        WebhookKind::Incoming => {
            if input.url.is_some() {
                return Err(invalid("Only an outgoing webhook takes an address.").at("url"));
            }
            let name = name.ok_or_else(|| invalid("Enter a name.").at("name"))?;
            let channel = input.channel.ok_or_else(|| invalid("Pick a channel.").at("channel"))?;
            Ok(Wanted::Incoming(Incoming { name, channel, question: input.question }))
        }
        WebhookKind::Outgoing => {
            if input.channel.is_some() {
                return Err(invalid("Only an incoming webhook has a channel.").at("channel"));
            }
            let (url, host) = address(input.url.as_deref().unwrap_or_default()).map_err(|e| e.at("url"))?;
            let name = name.unwrap_or_else(|| host.chars().take(80).collect());
            Ok(Wanted::Outgoing(Outgoing { name, url, host, input }))
        }
    }
}

/// The channel that an incoming webhook would post in, and its name.
fn where_to(tx: &Transaction, channel: &ChannelRef, me: i64) -> store::Result<(i64, String)> {
    let (channel, name) = chat::named(tx, channel, me)?;
    chat::can_write(tx, channel.id, me)?;
    Ok((channel.id, name))
}

/// The host keeps the address for the one-time answer. Only the digest enters the workspace.
pub fn post_url(site: Option<&str>, workspace: &str) -> Result<(String, [u8; 32]), ApiError> {
    let site = site.ok_or_else(|| invalid("This request doesn’t say at which address people open moot."))?;
    let token = secrets::secret()?;
    Ok((format!("{site}/{workspace}/hooks/{token}"), secrets::hash(&token)))
}

/// The server holds its turn on account handles through the workspace commit.
pub struct Bot<'a> {
    pub accounts: &'a Handles,
    pub hash: &'a [u8; 32],
}

impl Incoming {
    pub fn ask_create(self, tx: &Transaction, caller: &Caller, now: Time) -> store::Result<Asked> {
        let me = may(tx, caller, now)?;
        room(tx)?;
        let (id, channel) = where_to(tx, &self.channel, me)?;
        let line = format!("{}, into #{channel}", text::quoted(&self.name));
        let input = CreateWebhook {
            kind: WebhookKind::Incoming,
            name: Some(self.name),
            channel: Some(ChannelRef::Id(id)),
            url: None,
            question: self.question,
        };
        Asked::new(input, Some(vec![line]))
    }

    pub fn create(
        self,
        tx: &Transaction,
        out: &mut Out,
        caller: &Caller,
        actor: Actor,
        now: Time,
        bot: Bot,
    ) -> store::Result<Webhook> {
        let Self { name, channel, .. } = self;
        let Bot { accounts, hash } = bot;
        let me = may(tx, caller, now)?;
        let (channel, _) = where_to(tx, &channel, me)?;
        room(tx)?;
        let handle = free_handle(tx, accounts, &name)?;
        let bot = NewUser { account: None, handle: &handle, name: &name, role: Role::Member };
        let bot = store::add_user(tx, &bot, now)?;
        out.events.push(Sent::to_everyone(EventBody::UserCreated { user: store::user(tx, &UserRef::Id(bot))? }));
        membership::enter(tx, out, channel, bot, me, now)?;
        let hook = store::add_webhook(tx, &name, Way::Incoming { channel_id: channel, user_id: bot, hash }, me, now)?;
        out.note(actor.on("webhook", hook.id).in_channel(channel));
        Ok(hook)
    }
}

impl CheckedOutgoing {
    pub fn ask_create(self, tx: &Transaction, caller: &Caller, now: Time) -> store::Result<Asked> {
        may(tx, caller, now)?;
        room(tx)?;
        let Outgoing { name, host, input, .. } = self.0;
        let all = "It gets what is written in public channels.";
        let line = format!("{}, to {host}. {all}", text::quoted(&name));
        Asked::new(CreateWebhook { name: Some(name), ..input }, Some(vec![line]))
    }

    pub fn create(
        self,
        tx: &Transaction,
        out: &mut Out,
        caller: &Caller,
        actor: Actor,
        now: Time,
        secret: &str,
    ) -> store::Result<Webhook> {
        let me = may(tx, caller, now)?;
        room(tx)?;
        let Outgoing { name, url, .. } = self.0;
        let hook = store::add_webhook(tx, &name, Way::Outgoing { url: url.as_str(), secret }, me, now)?;
        out.note(actor.on("webhook", hook.id));
        Ok(hook)
    }
}

fn room(tx: &Transaction) -> store::Result<()> {
    if store::webhooks(tx)?.len() >= MOST as usize {
        let text = format!("There are already {MOST} webhooks. Delete one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

/// The handle for a bot that is called so, one that nobody here and no account has, and that is kept for none.
fn free_handle(tx: &Transaction, accounts: &Handles, name: &str) -> store::Result<String> {
    let wanted = text::handle_of(name);
    let (mut handle, mut n) = (wanted.clone(), 1);
    // Fails for a word that means everybody.
    while text::handle(&handle).is_err()
        || accounts.of.values().any(|taken| *taken == handle)
        || accounts.kept.contains(&handle)
        || store::is_handle_taken(tx, &handle, None)?
    {
        n += 1;
        handle = text::numbered(&wanted, n);
    }
    Ok(handle)
}

/// Where events go, as a browser would write it, and its host.
pub(crate) fn address(typed: &str) -> Result<(Url, String), ApiError> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(invalid("Enter an address."));
    }
    let wrong = || invalid("Enter an address that starts with https:// or http://.");
    let url = Url::parse(typed).ok().filter(|url| matches!(url.scheme(), "https" | "http"));
    let url = url.ok_or_else(wrong)?;
    if url.as_str().len() > LONGEST {
        return Err(invalid(format!("Use at most {LONGEST} characters.")));
    }
    // All of it: whose it is stands at the end.
    let host = url.host_str().ok_or_else(wrong)?.to_string();
    Ok((url, host))
}

/// Of an address.
const LONGEST: usize = 2000;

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
