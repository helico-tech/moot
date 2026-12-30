//! Web Push on both hosts. The host checks sessions, presence and the connection to the service.
use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use http::{HeaderValue, Request};
use moot_api::{ApiError, Done, Message, PushKey, UnsubscribePush, UserRef};
use serde_json::json;
use url::Url;
use web_push_native::{
    Auth, WebPushBuilder,
    jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair},
    p256::{PublicKey, ecdsa::SigningKey, elliptic_curve::Generate},
};

use crate::input::invalid;
use crate::store::{self, Subscription, Transaction};
use crate::text;

/// Whom moot sends to: the makers of the browsers. A dot at the start stands for every name under it.
pub(crate) const SERVICES: [&str; 4] =
    ["fcm.googleapis.com", ".push.services.mozilla.com", ".push.apple.com", ".notify.windows.com"];
/// The longest address of a browser there, in bytes. Those that they give have a few hundred.
const LONGEST: usize = 2000;
/// For how long the push service keeps one for a device that is off.
const KEPT: Duration = Duration::from_secs(12 * 60 * 60);
/// How much of a message it shows, in characters.
const SHOWN: usize = 140;

/// Make the signing key in the same transaction as the first member. Never replace an existing key.
pub(crate) fn make_key(tx: &Transaction) -> store::Result<()> {
    if store::push_key(tx)?.is_none() {
        let key = SigningKey::try_generate().map_err(|_| crate::no_random())?;
        store::set_push_key(tx, &key.to_bytes())?;
    }
    Ok(())
}

fn pair(private: Option<&[u8]>) -> Result<ES256KeyPair, &'static str> {
    let private = private.ok_or("no key for pushes")?;
    ES256KeyPair::from_bytes(private).map_err(|_| "the key for pushes does not work")
}

/// What a browser subscribes with.
pub fn public_key(private: Option<&[u8]>) -> Result<PushKey, &'static str> {
    let key = pair(private)?.public_key().public_key().to_bytes_uncompressed();
    Ok(PushKey { key: URL_SAFE_NO_PAD.encode(key) })
}

/// Only the caller's own browser, or all their browsers in this workspace.
pub fn unsubscribe(tx: &Transaction, me: i64, input: UnsubscribePush) -> store::Result<Done> {
    match input.endpoint {
        Some(endpoint) => store::remove_subscription(tx, me, &endpoint)?,
        None => store::turn_pushes_off(tx, me)?,
    }
    Ok(Done {})
}

/// Which browser maker this address belongs to.
pub fn service_of(endpoint: &str) -> Option<&'static str> {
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

/// Keep the checked subscription with its encryption keys through the last read.
pub struct Browser {
    to: Subscription,
    builder: WebPushBuilder,
}

/// Check both the service and the browser keys, including on rows read back for delivery.
pub fn check(new: &Subscription) -> Result<Browser, ApiError> {
    if service_of(&new.endpoint).is_none() {
        return Err(invalid("moot does not know this push service.").at("endpoint"));
    }
    addressed(new)
}

pub(crate) fn addressed(to: &Subscription) -> Result<Browser, ApiError> {
    let wrong = |field| invalid("Send what the browser gave you.").at(field);
    let bytes = |text: &str| URL_SAFE_NO_PAD.decode(text).ok();
    let key = bytes(&to.p256dh).and_then(|key| PublicKey::from_sec1_bytes(&key).ok()).ok_or_else(|| wrong("p256dh"))?;
    let auth = bytes(&to.auth).and_then(|auth| Auth::try_from(auth).ok()).ok_or_else(|| wrong("auth"))?;
    let endpoint = to.endpoint.parse().map_err(|_| wrong("endpoint"))?;
    let builder = WebPushBuilder::new(endpoint, key, auth).with_valid_duration(KEPT);
    Ok(Browser { to: to.clone(), builder })
}

/// One group per person to notify, even if they have no subscribed browsers.
pub fn recipients(tx: &Transaction, message_id: i64) -> store::Result<Vec<Vec<Subscription>>> {
    store::notified(tx, message_id)?.into_iter().map(|user| store::subscriptions_of(tx, user)).collect()
}

/// What a message looks like on a lock screen.
pub struct News {
    builder: WebPushBuilder,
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

/// What to tell this browser. `None`: nothing any more. It can have waited for a while, and since then the message can have been
/// deleted, the person can have left, and the browser can have taken its subscription back.
pub fn news(tx: &Transaction, message_id: i64, browser: Browser) -> store::Result<Option<News>> {
    let to = &browser.to;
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
    let workspace = store::workspace(tx)?;
    let (id, address) = (workspace.id, workspace.address);
    Ok(Some(News {
        builder: browser.builder,
        title: channel.name.map_or(author.clone(), |name| format!("{author} in #{name}")),
        workspace: workspace.name,
        body: body(&message),
        tag: format!("{id}-message-{message_id}"),
        url: match message.thread_id {
            None => format!("/{address}/c/{}?m={message_id}", channel.id),
            Some(root) => format!("/{address}/c/{}/t/{root}?m={message_id}", channel.id),
        },
        key: store::push_key(tx)?,
    }))
}

impl News {
    /// Build the signed request outside the transaction, for the browser checked for this attempt.
    pub fn encrypt(self, workspaces: u32, site: Option<&str>) -> Result<Request<Vec<u8>>, &'static str> {
        let title = if workspaces > 1 { format!("{} · {}", self.title, self.workspace) } else { self.title };
        let what = json!({"title": title, "body": self.body, "tag": self.tag, "url": self.url}).to_string();
        let contact = site.filter(|url| url.starts_with("https://")).unwrap_or("https://moot.helico.app");
        let key = pair(self.key.as_deref()).map_err(|_| "broken_key")?;
        let mut push = self.builder.with_vapid(&key, contact).build(what).map_err(|_| "broken_key")?;
        // Without it a phone that sleeps may get it much later.
        push.headers_mut().insert("urgency", HeaderValue::from_static("high"));
        Ok(push)
    }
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
        let field = |endpoint: &str| String::from(check(&to(endpoint)).err().unwrap().field.unwrap());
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
