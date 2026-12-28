//! Web Push: a message for somebody goes, encrypted for their browser, to the push service of its maker. contract.md, section 6,
//! "Who is notified".

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::{ApiError, Message, UserRef};
use reqwest::{Client, Url, redirect::Policy};
use serde_json::json;
use tokio::time::Instant;
use web_push_native::{
    Auth, WebPushBuilder,
    jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair},
    p256::PublicKey,
};

use crate::events::Times;
use crate::hooks::NotSent;
use crate::log::{self, event, no_answer};
use crate::ops::invalid;
use crate::store::{self, Error, Store, Subscription, Transaction};
use crate::turns::{Silent, Turns, Whose};
use crate::{App, Server, auth, text};

/// Whom moot sends to: the makers of the browsers. A dot at the start stands for every name under it.
const SERVICES: [&str; 4] =
    ["fcm.googleapis.com", ".push.services.mozilla.com", ".push.apple.com", ".notify.windows.com"];
/// The longest address of a browser there, in bytes. Those that they give have a few hundred.
const LONGEST: usize = 2000;
/// For the connection alone: a firewall that drops everything on its way to one of them holds a place no longer than this.
const CONNECT: Duration = Duration::from_secs(3);
/// For how long the push service keeps one for a device that is off.
const KEPT: Duration = Duration::from_secs(12 * 60 * 60);
/// How much of a message it shows, in characters.
const SHOWN: usize = 140;

/// What sends them, for all workspaces.
#[derive(Default)]
pub struct Post {
    /// Made for the first push: a server without one never needs it.
    client: OnceLock<Option<Client>>,
    turns: Arc<Turns<Push>>,
    silent: Silent,
    workspaces: Mutex<HashMap<i64, Weak<Store>>>,
    failures: Mutex<HashMap<&'static str, Failures>>,
}

/// One message for one browser. What it says is read when its turn comes.
struct Push {
    app: Arc<App>,
    message_id: i64,
    service: Option<&'static str>,
    to: Subscription,
    /// For the log: it comes from the request that wrote the message.
    request: Option<Arc<log::Request>>,
}

/// Ten minutes with no success, and three different browsers failing in that time, or all there are.
const WINDOW: i64 = 10 * 60_000;

struct Failures {
    since: i64,
    timer: tokio::task::AbortHandle,
    failed: i64,
    reason: &'static str,
    /// Only the last three different browsers can matter. No addresses.
    recent: Vec<([u8; 32], i64)>,
    down: bool,
}

impl Post {
    pub(crate) fn add_workspace(&self, id: i64, store: &Arc<Store>) {
        self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).insert(id, Arc::downgrade(store));
    }

    pub(crate) fn down(&self, service: &str) -> bool {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner).get(service).is_some_and(|one| one.down)
    }

    fn sent(&self, service: &'static str) {
        let mut all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = all.remove(service) {
            one.timer.abort();
            if one.down {
                event::push::works_again { service, failed: one.failed }.log();
            }
        }
    }

    async fn failed(self: &Arc<Self>, service: &'static str, endpoint: &str, reason: &'static str, now: i64) {
        {
            let mut all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
            let one = all.entry(service).or_insert_with(|| {
                // Also when nothing more is sent. Never keep a workspace open for this.
                let post = Arc::downgrade(self);
                let timer = log::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(WINDOW as u64)).await;
                    if let Some(post) = post.upgrade() {
                        post.check(service, now + WINDOW).await;
                    }
                });
                Failures { since: now, timer: timer.abort_handle(), failed: 0, reason, recent: Vec::new(), down: false }
            });
            one.failed += 1;
            if one.down {
                return;
            }
            one.reason = reason;
            let browser = auth::hash(endpoint);
            one.recent.retain(|(id, _)| *id != browser);
            one.recent.insert(0, (browser, now));
            one.recent.truncate(3);
            if now - one.since < WINDOW {
                return;
            }
        }
        self.check(service, now).await;
    }

    async fn check(&self, service: &'static str, now: i64) {
        let (since, failed, recent) = {
            let all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(one) = all.get(service) else { return };
            if one.down || now - one.since < WINDOW {
                return;
            }
            let recent = one.recent.iter().filter(|(_, when)| now - when <= WINDOW).map(|(id, _)| *id);
            (one.since, one.failed, recent.collect::<Vec<_>>())
        };
        if recent.len() < 3 && !self.all_failed(service, &recent).await {
            return;
        }
        // A success, or a more recent check, can have come in while looking at the subscriptions.
        let mut all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = all.get_mut(service)
            && !one.down
            && (one.since, one.failed) == (since, failed)
        {
            one.down = true;
            event::push::service_down { service, reason: one.reason, browsers: recent.len() as i64 }.log();
        }
    }

    /// Only needed when there may be just one or two for this service, counting all workspaces.
    async fn all_failed(&self, service: &'static str, recent: &[[u8; 32]]) -> bool {
        let stores = self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut found = false;
        for (workspace, store) in stores {
            let Some(store) = store.upgrade() else { continue };
            let recent = recent.to_vec();
            let browsers = store.read(move |tx| {
                Subscription::all_failed(tx, |endpoint| {
                    (service_of(endpoint).unwrap_or("test") == service).then(|| recent.contains(&auth::hash(endpoint)))
                })
            });
            match browsers.await {
                Ok(None) => continue,
                Ok(Some(false)) => return false,
                Ok(Some(true)) => found = true,
                Err(e) => {
                    not_sent(workspace, Some(service), e.into());
                    return false;
                }
            }
        }
        found
    }

    fn client(&self, times: &Times) -> Result<&Client, &'static str> {
        // No redirects: they could lead to a server that nobody checked.
        let make =
            || Client::builder().connect_timeout(CONNECT).timeout(times.push).redirect(Policy::none()).build().ok();
        self.client.get_or_init(make).as_ref().ok_or("tls")
    }
}

/// Makes the key of a workspace that has none yet.
pub fn make_key(tx: &Transaction) -> store::Result<()> {
    match store::push_key(tx)? {
        Some(_) => Ok(()),
        None => store::set_push_key(tx, &ES256KeyPair::generate().to_bytes()),
    }
}

fn pair(private: Option<&[u8]>) -> Result<ES256KeyPair, Error> {
    let private = private.ok_or_else(|| Error::Other("no key for pushes".into()))?;
    ES256KeyPair::from_bytes(private).map_err(|_| Error::Other("the key for pushes does not work".into()))
}

/// What a browser subscribes with.
pub fn public_key(private: Option<&[u8]>) -> Result<String, Error> {
    Ok(URL_SAFE_NO_PAD.encode(pair(private)?.public_key().public_key().to_bytes_uncompressed()))
}

/// Which of [`SERVICES`] this address is of.
fn service_of(endpoint: &str) -> Option<&'static str> {
    if endpoint.len() > LONGEST {
        return None;
    }
    // Read as the client that sends reads it, so both see the same host.
    let url = Url::parse(endpoint).ok()?;
    let bare = url.port().is_none() && url.username().is_empty() && url.password().is_none();
    let host = url.host_str().filter(|_| url.scheme() == "https" && bare)?;
    let name =
        SERVICES.into_iter().find(|one| if one.starts_with('.') { host.ends_with(one) } else { host == *one })?;
    Some(name.trim_start_matches('.'))
}

/// Test servers can also send to their own receiver. Its address is never a service label.
pub(crate) fn service(endpoint: &str, any: bool) -> Option<&'static str> {
    service_of(endpoint).or(any.then_some("test"))
}

/// Whether moot can send there. The server calls this address, so it is not one that somebody made up.
pub fn check(new: &Subscription) -> Result<(), ApiError> {
    if service_of(&new.endpoint).is_none() {
        return Err(invalid("moot does not know this push service.").at("endpoint"));
    }
    addressed(new).map(drop)
}

fn addressed(to: &Subscription) -> Result<WebPushBuilder, ApiError> {
    let wrong = |field| invalid("Send what the browser gave you.").at(field);
    let bytes = |text: &str| URL_SAFE_NO_PAD.decode(text).ok();
    let key = bytes(&to.p256dh).and_then(|key| PublicKey::from_sec1_bytes(&key).ok()).ok_or_else(|| wrong("p256dh"))?;
    let auth = bytes(&to.auth).and_then(|auth| Auth::try_from(auth).ok()).ok_or_else(|| wrong("auth"))?;
    let endpoint = to.endpoint.parse().map_err(|_| wrong("endpoint"))?;
    Ok(WebPushBuilder::new(endpoint, key, auth).with_valid_duration(KEPT))
}

/// What a message looks like on a lock screen.
struct News {
    /// `Anna in #plans`, or `Anna` in a direct message.
    title: String,
    /// Behind the title, for who is in more than one workspace.
    workspace: String,
    body: String,
    tag: String,
    url: String,
    /// The private key.
    key: Option<Vec<u8>>,
}

/// Lets everyone know whom a new message is for, once it is stored. It returns at once: nobody waits for a push service.
// shortcut: what is on its way when the server stops is lost, keep them in a table when somebody misses one
pub fn tell(app: &App, message_id: i64) {
    // Nothing of the made-up team leaves the server.
    if app.demo {
        return;
    }
    let (app, request) = (Arc::new(app.clone()), log::Request::behind("pushes", Some(app.id)));
    let work = async move {
        let everyone = app.store.read(move |tx| {
            let people = store::notified(tx, message_id)?;
            people.into_iter().map(|user| store::subscriptions_of(tx, user)).collect::<store::Result<Vec<_>>>()
        });
        let everyone = match everyone.await {
            Ok(everyone) => everyone,
            Err(e) => return not_sent(app.id, None, e.into()),
        };
        let now = app.clock.now();
        let mut all = Vec::new();
        for browsers in everyone {
            if browsers.is_empty() {
                skipped(&app, None, "no_subscription");
            }
            for to in browsers {
                let service = service(&to.endpoint, app.any_push_service);
                if app.streams.is_looking(to.user_id, now) {
                    skipped(&app, service, "looking");
                    continue;
                }
                let whose = Whose { service: service.unwrap_or_default(), workspace: app.id, user: to.user_id };
                all.push((whose, Push { app: app.clone(), message_id, service, to, request: log::now() }));
            }
        }
        let dropped = app.post.turns.add(app.id, all.into_iter());
        if app.is_closed() {
            // It was deleted meanwhile, and what waits would keep it open.
            return forget_all(&app);
        }
        if dropped > 0 {
            event::push::dropped { workspace: app.id, pushes: dropped as i64 }.log();
        }
        send(&app.post);
    };
    tokio::spawn(log::within(request, work));
}

/// Nothing more goes out for a workspace that was deleted.
pub fn forget_all(app: &App) {
    app.post.turns.forget(app.id);
    app.post.workspaces.lock().unwrap_or_else(PoisonError::into_inner).remove(&app.id);
}

/// Sends what has its turn now. Each that is done makes a place for another one.
fn send(post: &Arc<Post>) {
    while let Some((turn, push)) = post.turns.next() {
        let post = post.clone();
        tokio::spawn(log::again(push.request.clone(), async move {
            let began = std::time::Instant::now();
            let done = tokio::select! {
                done = attempt(&push) => done,
                () = push.app.closed() => Attempt::Skipped("deleted"),
            };
            match done {
                Attempt::Sent => {
                    crate::hour::push(true);
                    push.app.deliveries.push(push.service, true, push.app.clock.now());
                    if let Some(service) = push.service {
                        event::push::sent { service, ms: log::ms(began) }.log();
                        post.sent(service);
                    }
                }
                Attempt::Skipped(reason) => skipped(&push.app, push.service, reason),
                Attempt::Failed(why) => {
                    crate::hour::push(false);
                    push.app.deliveries.push(push.service, false, push.app.clock.now());
                    let reason = why.reason;
                    not_sent(push.app.id, push.service, why);
                    // A broken row or a database failure says nothing about the service.
                    if let Some(service) = push.service
                        && !matches!(reason, "not_allowed" | "broken_key" | "database")
                    {
                        post.failed(service, &push.to.endpoint, reason, push.app.clock.now().0).await;
                    }
                }
            }
            drop(turn);
            send(&post);
        }));
    }
}

/// What to tell this browser. `None`: nothing any more. It can have waited for a while, and since then the message can have been
/// deleted, the person can have left, and the browser can have taken its subscription back.
fn news(tx: &Transaction, app: &App, message_id: i64, to: &Subscription) -> store::Result<Option<News>> {
    let is_for_them = store::notified(tx, message_id)?.contains(&to.user_id);
    if !is_for_them || !store::subscriptions_of(tx, to.user_id)?.contains(to) {
        return Ok(None);
    }
    let message = store::message(tx, message_id)?;
    if message.deleted_at.is_some() {
        return Ok(None);
    }
    let author = store::user(tx, &UserRef::Id(message.user_id))?.name;
    let channel = store::channel(tx, message.channel_id)?;
    let (id, address) = (app.id, &app.address);
    Ok(Some(News {
        title: channel.name.map_or(author.clone(), |name| format!("{author} in #{name}")),
        workspace: store::workspace(tx)?.name,
        body: body(&message),
        tag: format!("{id}-message-{message_id}"),
        url: match message.thread_id {
            None => format!("/{address}/c/{}?m={message_id}", channel.id),
            Some(root) => format!("/{address}/c/{}/t/{root}?m={message_id}", channel.id),
        },
        key: store::push_key(tx)?,
    }))
}

/// The line in the log. Never the address: whoever knows it can send there.
fn not_sent(workspace: i64, service: Option<&'static str>, why: NotSent) {
    let NotSent { reason, status, cause } = why;
    event::push::failed { workspace, service, reason, status, cause }.log();
}

enum Attempt {
    Sent,
    Skipped(&'static str),
    Failed(NotSent),
}

/// It is tried once.
async fn attempt(push: &Push) -> Attempt {
    send_once(push).await.unwrap_or_else(Attempt::Failed)
}

async fn send_once(push: &Push) -> Result<Attempt, NotSent> {
    let Push { app, message_id, service, to, .. } = push;
    if app.post.silent.rests(&to.endpoint, Instant::now()) {
        return Ok(Attempt::Skipped("resting"));
    }
    // Again: the row can have come with a data folder of somebody else.
    if service.is_none() {
        forget(app, to, "not_allowed").await?;
        return Err("not_allowed".into());
    }
    let addressed = match addressed(to) {
        Ok(addressed) => addressed,
        Err(_) => {
            forget(app, to, "broken_key").await?;
            return Err("broken_key".into());
        }
    };
    let (session, now) = (to.session_id, app.clock.now());
    // As late as can be: whoever has signed out since gets nothing more on that device.
    let workspaces = app.accounts.read(move |tx| store::workspaces_of_session(tx, session, now)).await;
    let Some(workspaces) = workspaces? else {
        forget(app, to, "signed_out").await?;
        return Ok(Attempt::Skipped("signed_out"));
    };
    let (here, id, browser) = (app.clone(), *message_id, to.clone());
    let news = app.store.read(move |tx| news(tx, &here, id, &browser)).await?;
    let Some(news) = news else { return Ok(Attempt::Skipped("deleted")) };
    let title = if workspaces > 1 { &format!("{} · {}", news.title, news.workspace) } else { &news.title };
    let what = json!({"title": title, "body": news.body, "tag": news.tag, "url": news.url}).to_string();

    let contact = app.url.as_deref().filter(|url| url.starts_with("https://")).unwrap_or("https://moot.helico.app");
    let key = pair(news.key.as_deref()).map_err(|_| "broken_key")?;
    let push = addressed.with_vapid(&key, contact);
    let push = push.build(what).map_err(|_| "broken_key")?;
    let (mut parts, body) = push.into_parts();
    // Without it a phone that sleeps may get it much later.
    parts.headers.insert("urgency", HeaderValue::from_static("high"));
    let answer = app.post.client(&app.times)?.post(&to.endpoint).headers(parts.headers).body(body).send().await;
    let answered = !answer.as_ref().is_err_and(reqwest::Error::is_timeout);
    if app.post.silent.note(&to.endpoint, answered, Instant::now()) {
        return Err("silent".into());
    }
    let answer = answer.map_err(|e| no_answer(&e))?;
    match answer.status() {
        // The browser has taken its subscription back.
        StatusCode::NOT_FOUND | StatusCode::GONE => {
            forget(app, to, "gone").await?;
            Ok(Attempt::Skipped("gone"))
        }
        status if status.is_success() => Ok(Attempt::Sent),
        status if *service == Some("push.apple.com") => {
            Err(NotSent { reason: apple_reason(answer).await, ..status.into() })
        }
        status => Err(status.into()),
    }
}

/// Apple tells what went wrong. Never copy words from the answer, even when it says it is JSON.
async fn apple_reason(mut answer: reqwest::Response) -> &'static str {
    const MOST: usize = 1024;
    let mut body = Vec::new();
    while body.len() < MOST {
        match answer.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= MOST - body.len() => body.extend_from_slice(&chunk),
            Ok(None) => break,
            _ => return "other",
        }
    }
    let Ok(answer) = serde_json::from_slice::<serde_json::Value>(&body) else { return "other" };
    ["BadJwtToken", "VapidPkHashMismatch"].into_iter().find(|word| answer["reason"] == *word).unwrap_or("other")
}

fn skipped(app: &App, service: Option<&'static str>, reason: &'static str) {
    app.deliveries.skipped(service, reason);
    event::push::skipped { reason }.log();
}

pub(crate) fn too_many(app: &App, user: i64) {
    skipped(app, None, "too_many");
    event::push::ended { workspace: app.id, user, reason: "too_many" }.log();
}

async fn forget(app: &App, to: &Subscription, reason: &'static str) -> store::Result<()> {
    let old = to.clone();
    if app.store.write(move |tx, _| store::end_subscription(tx, &old)).await? {
        event::push::ended { workspace: app.id, user: to.user_id, reason }.log();
    }
    Ok(())
}

/// Takes away the subscriptions of sessions that have ended, in every workspace, and their word that somebody is there: from now on
/// the pushes go to the other devices. Nothing goes to the ended ones any more in any case: see [`attempt`]. So a failure is only a
/// line in the log, and the next clean-up does it.
pub async fn end_old(server: &Server) {
    for app in server.workspaces() {
        if let Err(e) = end_old_in(&app).await {
            event::server::not_cleaned { what: "pushes", workspace: Some(app.id), cause: (&e).into() }.log();
        }
    }
}

async fn end_old_in(app: &App) -> store::Result<()> {
    let (mut sessions, now) = (app.store.read(store::subscribed_sessions).await?, app.clock.now());
    sessions.extend(app.streams.sessions());
    if sessions.is_empty() {
        return Ok(());
    }
    let ended = app.accounts.read(move |tx| {
        let all = sessions.into_iter().map(|id| Ok((id, store::still_signed_in(tx, id, now)?)));
        let all = all.collect::<store::Result<Vec<_>>>()?;
        Ok(all.into_iter().filter(|(_, still)| !still).map(|(id, _)| id).collect::<Vec<_>>())
    });
    let ended = ended.await?;
    if ended.is_empty() {
        return Ok(());
    }
    app.streams.end(&ended);
    app.active();
    let users = app.store.write(move |tx, _| store::end_subscriptions(tx, &ended)).await?;
    for user in users {
        event::push::ended { workspace: app.id, user, reason: "signed_out" }.log();
    }
    Ok(())
}

/// A message in one line of plain text.
fn body(message: &Message) -> String {
    let files = message.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>().join(", ");
    match plain(&message.text) {
        // Signs alone, or nothing at all.
        text if text.is_empty() && message.text.is_empty() => cut(&format!("Sent {files}")),
        text if text.is_empty() => cut(&text::line(&message.text)),
        text => cut(&text),
    }
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(SHOWN - 1) {
        Some((at, last)) if at + last.len_utf8() < text.len() => format!("{}…", text[..at].trim_end()),
        _ => text.into(),
    }
}

/// Without the signs of Markdown.
fn plain(text: &str) -> String {
    let text = labels(text);
    let lines = text.lines().map(|line| line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '#' | '>')));
    let signs = |c: &char| !matches!(c, '`' | '*' | '~');
    text::line(&lines.collect::<Vec<_>>().join("\n").chars().filter(signs).collect::<String>())
}

/// Where the address after `](` ends: at its own bracket, so that `/wiki/Foo_(bar)` is whole. When none is, at the first one.
/// An address has no spaces: a bracket behind one is of the text.
fn address_end(link: &str) -> Option<usize> {
    let mut open = 0;
    let address = link.split(char::is_whitespace).next()?;
    let mut ends = address.match_indices(['(', ')']).filter(|(_, bracket)| {
        open += if *bracket == "(" { 1 } else { -1 };
        open == 0
    });
    ends.next().map(|(at, _)| at).or_else(|| link.find(')'))
}

/// `[the plan](https://…)` becomes `the plan`.
fn labels(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(middle) = rest.find("](") {
        let Some(end) = address_end(&rest[middle..]) else { break };
        match rest[..middle].rfind('[') {
            Some(start) => {
                // A picture is a link with a sign before it.
                let before = &rest[..start];
                out.push_str(before.strip_suffix('!').unwrap_or(before));
                out.push_str(&rest[start + 1..middle]);
            }
            None => out.push_str(&rest[..=middle + end]),
        }
        rest = &rest[middle + end + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use moot_api::{File, Time};

    use super::*;

    #[test]
    fn a_message_is_one_line_of_plain_text() {
        for (text, line) in [
            ("The new rack is in.", "The new rack is in."),
            ("**Rack** is ~~out~~ *in*\n\n`cargo run`", "Rack is out in cargo run"),
            ("# News\n> > said @anna\n  ## more\nnumber #1", "News said @anna more number #1"),
            ("see [the *plan*](https://x.nl/a?b=1) and [this](https://y.nl)", "see the plan and this"),
            ("![a rack](https://x.nl/a.png)!", "a rack!"),
            ("a](b) [c](d", "a](b) [c](d"),
            ("[Foo](https://x.nl/wiki/Foo_(bar)), and (so) on", "Foo, and (so) on"),
            ("[a](b(c) more", "a more"),
            ("[plan](https://x.nl/a(b) is ready, tell Ben (and Ada)) now", "plan is ready, tell Ben (and Ada)) now"),
            ("[[a](b)", "[a"),
            ("```js\nlet a = 1;\n```", "js let a = 1;"),
            ("snake_case and 田中", "snake_case and 田中"),
            ("left\u{202e}right", "leftright"),
            ("***", ""),
        ] {
            assert_eq!(plain(text), line, "{text:?}");
        }
        // Long and hostile: it takes no longer than it is long.
        assert_eq!(plain(&"[".repeat(8000)).len(), 8000);
        assert_eq!(plain(&"](".repeat(4000)).len(), 8000);
    }

    #[test]
    fn what_it_shows_is_short() {
        for (text, shown) in [
            ("é".repeat(140), "é".repeat(140)),
            ("é".repeat(141), "é".repeat(139) + "…"),
            ("é".repeat(138) + " and more", "é".repeat(138) + "…"),
            (String::new(), String::new()),
        ] {
            assert_eq!(cut(&text), shown);
        }
    }

    #[test]
    fn a_message_without_text_names_its_files() {
        let file = |name: &str| File {
            id: 1,
            user_id: 1,
            message_id: Some(1),
            name: name.into(),
            r#type: "application/pdf".into(),
            size: 1,
            width: None,
            height: None,
            url: "/harbour-bikes/files/1/x".into(),
            created_at: Time(0),
        };
        let message = |text: &str, files: &[&str]| Message {
            id: 1,
            channel_id: 1,
            user_id: 1,
            text: text.into(),
            thread_id: None,
            nonce: None,
            created_at: Time(0),
            edited_at: None,
            deleted_at: None,
            reply_count: 0,
            last_reply_at: None,
            reply_user_ids: Vec::new(),
            files: files.iter().map(|name| file(name)).collect(),
            reactions: Vec::new(),
            named_user_ids: Vec::new(),
            for_user_ids: Vec::new(),
        };
        for (text, files, shown) in [
            ("", &["plan.pdf"][..], "Sent plan.pdf"),
            ("", &["plan.pdf", "rack.png"], "Sent plan.pdf, rack.png"),
            ("Here", &["plan.pdf"], "Here"),
            ("***", &[], "***"),
        ] {
            assert_eq!(body(&message(text, files)), shown);
        }
    }

    #[tokio::test]
    async fn the_log_names_the_service_and_never_the_address() {
        // Nobody listens there.
        let refused = Client::new().post("http://127.0.0.1:1/only-this-browser").send().await.unwrap_err();
        assert_eq!(no_answer(&refused), "connect");
        let status = NotSent::from(StatusCode::FORBIDDEN);
        assert_eq!((status.reason, status.status), ("status", Some(403)));
        // One of our own list, whatever the address is.
        assert_eq!(service_of("https://fcm.googleapis.com/only-this-browser"), Some("fcm.googleapis.com"));
        assert_eq!(service_of("https://only-this-browser.example/"), None);
    }

    #[tokio::test]
    async fn only_our_words_from_the_first_kilobyte_of_apples_answer() {
        let answer = |body: String| reqwest::Response::from(axum::http::Response::new(body));
        for (word, expected) in
            [("BadJwtToken", "BadJwtToken"), ("VapidPkHashMismatch", "VapidPkHashMismatch"), ("private", "other")]
        {
            let body = json!({"reason": word, "message": "private"}).to_string();
            assert_eq!(apple_reason(answer(body.clone())).await, expected);
            assert_eq!(apple_reason(answer(format!("{}{body}", " ".repeat(1024)))).await, "other");
        }
        assert_eq!(apple_reason(answer("private".into())).await, "other");
    }

    #[tokio::test]
    async fn three_different_browsers_in_the_last_ten_minutes() {
        let post = Arc::new(Post::default());
        let failed = async |browser: &str, at| post.failed("test", browser, "timeout", at).await;
        let down = || post.down("test");
        failed("one", 0).await;
        failed("two", WINDOW - 1).await;
        failed("three", WINDOW - 1).await;
        assert!(!down());
        failed("two", WINDOW + 1).await;
        assert!(!down(), "one was too long ago, and two is the same browser");
        failed("one", WINDOW + 2).await;
        assert!(down());
        post.sent("another");
        assert!(down());
        post.sent("test");
        assert!(!down());
        post.check("test", 2 * WINDOW).await;
        assert!(!down());
    }

    #[test]
    fn only_the_browser_makers_are_called() {
        let to = |endpoint: &str| Subscription {
            user_id: 1,
            session_id: 1,
            endpoint: endpoint.into(),
            p256dh: String::new(),
            auth: String::new(),
        };
        // The address is checked first, and then the keys, which are empty here.
        let field = |endpoint: &str| String::from(check(&to(endpoint)).unwrap_err().field.unwrap());
        for known in [
            "https://fcm.googleapis.com/fcm/send/abc:def",
            "https://FCM.googleapis.com:443/wp/abc",
            "https://updates.push.services.mozilla.com/wpush/v2/abc",
            "https://web.push.apple.com/abc",
            "https://wns2-par02p.notify.windows.com/w/?token=abc",
        ] {
            assert_eq!(field(known), "p256dh", "{known}");
        }
        let long = format!("https://fcm.googleapis.com/{}", "a".repeat(LONGEST));
        for other in [
            "",
            "fcm.googleapis.com/abc",
            "http://fcm.googleapis.com/abc",
            "ftp://fcm.googleapis.com/abc",
            "https://example.com/abc",
            "https://127.0.0.1/abc",
            "https://[::1]/abc",
            "https://fcm.googleapis.com.example.com/abc",
            "https://notfcm.googleapis.com/abc",
            "https://fcm.googleapis.com./abc",
            "https://push.apple.com/abc",
            "https://evilpush.apple.com/abc",
            "https://example.com/.push.apple.com",
            "https://example.com?x=.push.apple.com",
            "https://example.com#.push.apple.com",
            "https://example.com\\@fcm.googleapis.com/abc",
            "https://fcm.googleapis.com@example.com/abc",
            "https://ada@fcm.googleapis.com/abc",
            "https://fcm.googleapis.com:8443/abc",
            &long,
        ] {
            assert_eq!(field(other), "endpoint", "{other}");
        }
    }
}
