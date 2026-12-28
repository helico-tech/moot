//! Web Push: a message for somebody goes, encrypted for their browser, to the push service of its maker. contract.md, section 6,
//! "Who is notified".

use std::sync::{Arc, OnceLock};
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
use crate::ops::invalid;
use crate::store::{self, Error, Subscription, Transaction};
use crate::turns::{Silent, Turns, WAITING, Whose};
use crate::{App, Server, log, text};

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
}

/// One message for one browser. What it says is read when its turn comes.
struct Push {
    app: Arc<App>,
    message_id: i64,
    to: Subscription,
}

impl Post {
    fn client(&self, times: &Times) -> Result<&Client, String> {
        // No redirects: they could lead to a server that nobody checked.
        let make =
            || Client::builder().connect_timeout(CONNECT).timeout(times.push).redirect(Policy::none()).build().ok();
        self.client.get_or_init(make).as_ref().ok_or_else(|| "this machine has no TLS for it".into())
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
    let private = private.ok_or_else(|| Error::Other("this workspace has no key for pushes".into()))?;
    ES256KeyPair::from_bytes(private).map_err(|e| Error::Other(format!("the key for pushes does not work: {e}")))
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
    SERVICES.into_iter().find(|one| if one.starts_with('.') { host.ends_with(one) } else { host == *one })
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
    let app = Arc::new(app.clone());
    tokio::spawn(async move {
        let everyone = app.store.read(move |tx| {
            let people = store::notified(tx, message_id)?;
            people.into_iter().map(|user| store::subscriptions_of(tx, user)).collect::<store::Result<Vec<_>>>()
        });
        let everyone = match everyone.await {
            Ok(everyone) => everyone.concat(),
            Err(e) => return log(format_args!("Cannot send the pushes of a message: {e}")),
        };
        let now = app.clock.now();
        let all = everyone.into_iter().filter(|to| !app.streams.is_looking(to.user_id, now)).map(|to| {
            let service = service_of(&to.endpoint).unwrap_or_default();
            let whose = Whose { service, workspace: app.id, user: to.user_id };
            (whose, Push { app: app.clone(), message_id, to })
        });
        let dropped = app.post.turns.add(app.id, all);
        if app.is_closed() {
            // It was deleted meanwhile, and what waits would keep it open.
            return forget_all(&app);
        }
        if dropped > 0 {
            log(format_args!(
                "Pushes of /{} that were not sent, because {WAITING} newer ones wait: {dropped}",
                app.address
            ));
        }
        send(&app.post);
    });
}

/// Nothing more goes out for a workspace that was deleted.
pub fn forget_all(app: &App) {
    app.post.turns.forget(app.id);
}

/// Sends what has its turn now. Each that is done makes a place for another one.
fn send(post: &Arc<Post>) {
    while let Some((turn, push)) = post.turns.next() {
        let post = post.clone();
        tokio::spawn(async move {
            let done = tokio::select! { done = attempt(&push) => done, () = push.app.closed() => Ok(()) };
            if let Err(why) = done {
                log(failed(&push.to.endpoint, &why));
            }
            drop(turn);
            send(&post);
        });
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

/// The line in the log. Never the whole address: whoever knows it can send there.
fn failed(endpoint: &str, why: &str) -> String {
    let host = Url::parse(endpoint).ok().and_then(|url| url.host_str().map(str::to_string));
    format!("A push to {} failed: {why}", host.unwrap_or_default())
}

/// It is tried once.
async fn attempt(push: &Push) -> Result<(), String> {
    let Push { app, message_id, to } = push;
    if app.post.silent.rests(&to.endpoint, Instant::now()) {
        return Ok(());
    }
    // Again: the row can have come with a data folder of somebody else.
    if !app.any_push_service
        && let Err(e) = check(to)
    {
        forget(app, to).await?;
        return Err(e.message);
    }
    let (session, now) = (to.session_id, app.clock.now());
    // As late as can be: whoever has signed out since gets nothing more on that device.
    let workspaces = app.accounts.read(move |tx| store::workspaces_of_session(tx, session, now)).await;
    let Some(workspaces) = workspaces.map_err(|e| e.to_string())? else { return forget(app, to).await };
    let (here, id, browser) = (app.clone(), *message_id, to.clone());
    let news = app.store.read(move |tx| news(tx, &here, id, &browser)).await.map_err(|e| e.to_string())?;
    let Some(news) = news else { return Ok(()) };
    let title = if workspaces > 1 { &format!("{} · {}", news.title, news.workspace) } else { &news.title };
    let what = json!({"title": title, "body": news.body, "tag": news.tag, "url": news.url}).to_string();

    let contact = app.url.as_deref().filter(|url| url.starts_with("https://")).unwrap_or("https://moot.helico.app");
    let key = pair(news.key.as_deref()).map_err(|e| e.to_string())?;
    let push =
        addressed(to).map_err(|e| e.message)?.with_vapid(&key, contact).build(what).map_err(|e| e.to_string())?;
    let (mut parts, body) = push.into_parts();
    // Without it a phone that sleeps may get it much later.
    parts.headers.insert("urgency", HeaderValue::from_static("high"));
    let answer = app.post.client(&app.times)?.post(&to.endpoint).headers(parts.headers).body(body).send().await;
    let answered = !answer.as_ref().is_err_and(reqwest::Error::is_timeout);
    if app.post.silent.note(&to.endpoint, answered, Instant::now()) {
        return Err("no answer again, so nothing goes to this browser for 5 minutes".into());
    }
    match answer.map_err(reason)?.status() {
        // The browser has taken its subscription back.
        StatusCode::NOT_FOUND | StatusCode::GONE => forget(app, to).await,
        status if status.is_success() => Ok(()),
        status => Err(status.to_string()),
    }
}

/// Not with [`reqwest::Error`]'s own words: those have the address in them.
fn reason(e: reqwest::Error) -> String {
    if e.is_timeout() {
        return "no answer in time".into();
    }
    let e = e.without_url();
    let mut last: &dyn std::error::Error = &e;
    while let Some(deeper) = last.source() {
        last = deeper;
    }
    last.to_string()
}

async fn forget(app: &App, to: &Subscription) -> Result<(), String> {
    let old = to.clone();
    app.store.write(move |tx, _| store::end_subscription(tx, &old)).await.map_err(|e| e.to_string())
}

/// Takes away the subscriptions of sessions that have ended, in every workspace, and their word that somebody is there: from now on
/// the pushes go to the other devices. Nothing goes to the ended ones any more in any case: see [`attempt`]. So a failure is only a
/// line in the log, and the next clean-up does it.
pub async fn end_old(server: &Server) {
    for app in server.workspaces() {
        if let Err(e) = end_old_in(&app).await {
            log(format_args!("Cannot remove the ended pushes of /{}: {e}", app.address));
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
    app.store.write(move |tx, _| store::end_subscriptions(tx, &ended)).await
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
    async fn the_log_names_the_host_and_never_the_address() {
        // Nobody listens there.
        let endpoint = "http://127.0.0.1:1/only-this-browser";
        let refused = reason(Client::new().post(endpoint).send().await.unwrap_err());
        for why in [&*refused, "500 Internal Server Error"] {
            let line = failed(endpoint, why);
            assert!(line.starts_with("A push to 127.0.0.1 failed: ") && line.ends_with(why), "{line}");
            assert!(!line.contains("only-this-browser"), "{line}");
        }
        assert!(refused.contains("refused"), "{refused}");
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
        let field = |endpoint: &str| check(&to(endpoint)).unwrap_err().field.unwrap();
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
