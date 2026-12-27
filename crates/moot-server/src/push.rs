//! Web Push: a message for somebody goes, encrypted for their browser, to the push service of its maker. contract.md, section 6,
//! "Who is notified".

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::{ApiError, Message, UserRef};
use reqwest::{Client, Url, redirect::Policy};
use serde_json::json;
use tokio::sync::Semaphore;
use web_push_native::{
    Auth, WebPushBuilder,
    jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair},
    p256::PublicKey,
};

use crate::ops::invalid;
use crate::store::{self, Error, Subscription, Transaction};
use crate::{App, Server, log, text};

/// Whom moot sends to: the makers of the browsers. A dot at the start stands for every name under it.
const SERVICES: [&str; 4] =
    ["fcm.googleapis.com", ".push.services.mozilla.com", ".push.apple.com", ".notify.windows.com"];
/// The longest address of a browser there, in bytes. Those that they give have a few hundred.
const LONGEST: usize = 2000;
/// How many go out at once. Each is an open connection.
const AT_ONCE: usize = 32;
const PATIENCE: Duration = Duration::from_secs(10);
/// For how long the push service keeps one for a device that is off.
const KEPT: Duration = Duration::from_secs(12 * 60 * 60);
/// How much of a message it shows, in characters.
const SHOWN: usize = 140;

/// What sends them, for all workspaces.
pub struct Post {
    /// Made for the first push: a server without one never needs it.
    client: OnceLock<Option<Client>>,
    turns: Semaphore,
}

impl Default for Post {
    fn default() -> Self {
        Self { client: OnceLock::new(), turns: Semaphore::new(AT_ONCE) }
    }
}

impl Post {
    fn client(&self) -> Result<&Client, String> {
        // No redirects: they could lead to a server that nobody checked.
        let make = || Client::builder().timeout(PATIENCE).redirect(Policy::none()).build().ok();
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

/// Whether moot can send there. The server calls this address, so it is not one that somebody made up.
pub fn check(new: &Subscription) -> Result<(), ApiError> {
    // Read as the client that sends reads it, so both see the same host.
    let is_known = |url: Url| {
        let bare = url.port().is_none() && url.username().is_empty() && url.password().is_none();
        let ours = |host: &str| {
            SERVICES.iter().any(|one| if one.starts_with('.') { host.ends_with(one) } else { host == *one })
        };
        url.scheme() == "https" && bare && url.host_str().is_some_and(ours)
    };
    if new.endpoint.len() > LONGEST || !Url::parse(&new.endpoint).is_ok_and(is_known) {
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
    let app = app.clone();
    tokio::spawn(async move {
        let (id, address) = (app.id, app.address.clone());
        match app.store.read(move |tx| news(tx, id, &address, message_id)).await {
            Ok(Some((news, everyone))) => {
                let news = Arc::new(news);
                let now = app.clock.now();
                for to in everyone.into_iter().filter(|to| !app.streams.is_looking(to.user_id, now)) {
                    tokio::spawn(deliver(app.clone(), news.clone(), to));
                }
            }
            Ok(None) => {}
            Err(e) => log(format_args!("Cannot send the pushes of a message: {e}")),
        }
    });
}

/// What to tell, and which browsers. `None`: it is not for anybody who has one, or it is gone already.
fn news(tx: &Transaction, id: i64, address: &str, message_id: i64) -> store::Result<Option<(News, Vec<Subscription>)>> {
    let people = store::notified(tx, message_id)?;
    let everyone =
        people.into_iter().map(|user| store::subscriptions_of(tx, user)).collect::<store::Result<Vec<_>>>()?;
    let everyone = everyone.concat();
    let message = store::message(tx, message_id)?;
    if everyone.is_empty() || message.deleted_at.is_some() {
        return Ok(None);
    }
    let author = store::user(tx, &UserRef::Id(message.user_id))?.name;
    let channel = store::channel(tx, message.channel_id)?;
    let news = News {
        title: channel.name.map_or(author.clone(), |name| format!("{author} in #{name}")),
        workspace: store::workspace(tx)?.name,
        body: body(&message),
        tag: format!("{id}-message-{message_id}"),
        url: match message.thread_id {
            None => format!("/{address}/c/{}?m={message_id}", channel.id),
            Some(root) => format!("/{address}/c/{}/t/{root}?m={message_id}", channel.id),
        },
        key: store::push_key(tx)?,
    };
    Ok(Some((news, everyone)))
}

/// One push to one browser. It is tried once.
async fn deliver(app: App, news: Arc<News>, to: Subscription) {
    let Ok(_turn) = app.post.turns.acquire().await else { return };
    if let Err(why) = attempt(&app, &news, &to).await {
        log(failed(&to.endpoint, &why));
    }
}

/// The line in the log. Never the whole address: whoever knows it can send there.
fn failed(endpoint: &str, why: &str) -> String {
    let host = Url::parse(endpoint).ok().and_then(|url| url.host_str().map(str::to_string));
    format!("A push to {} failed: {why}", host.unwrap_or_default())
}

async fn attempt(app: &App, news: &News, to: &Subscription) -> Result<(), String> {
    let (session, now) = (to.session_id, app.clock.now());
    // As late as can be: whoever has signed out since gets nothing more on that device.
    let workspaces = app.accounts.read(move |tx| store::workspaces_of_session(tx, session, now)).await;
    let Some(workspaces) = workspaces.map_err(|e| e.to_string())? else { return forget(app, to).await };
    let title = if workspaces > 1 { &format!("{} · {}", news.title, news.workspace) } else { &news.title };
    let what = json!({"title": title, "body": news.body, "tag": news.tag, "url": news.url}).to_string();

    let contact = app.url.as_deref().filter(|url| url.starts_with("https://")).unwrap_or("https://moot.helico.app");
    let key = pair(news.key.as_deref()).map_err(|e| e.to_string())?;
    let push =
        addressed(to).map_err(|e| e.message)?.with_vapid(&key, contact).build(what).map_err(|e| e.to_string())?;
    let (mut parts, body) = push.into_parts();
    // Without it a phone that sleeps may get it much later.
    parts.headers.insert("urgency", HeaderValue::from_static("high"));
    let answer = app.post.client()?.post(&to.endpoint).headers(parts.headers).body(body).send().await;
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
        return format!("no answer in {} seconds", PATIENCE.as_secs());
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

/// Takes away the subscriptions of sessions that have ended, in every workspace. Nothing goes to them any more in any case: see
/// [`attempt`]. So a failure is only a line in the log, and the next clean-up does it.
pub async fn end_old(server: &Server) {
    for app in server.workspaces() {
        if let Err(e) = end_old_in(&app).await {
            log(format_args!("Cannot remove the ended pushes of /{}: {e}", app.address));
        }
    }
}

async fn end_old_in(app: &App) -> store::Result<()> {
    let (sessions, now) = (app.store.read(store::subscribed_sessions).await?, app.clock.now());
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
fn address_end(link: &str) -> Option<usize> {
    let mut open = 0;
    let mut ends = link.match_indices(['(', ')']).filter(|(_, bracket)| {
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
            url: "/files/1/x".into(),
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
            mentions: Vec::new(),
            notifies: Vec::new(),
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
