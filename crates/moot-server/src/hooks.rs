//! Webhooks at work: what another tool posts, and the events that go out. The rules are in contract.md, section 8.

use std::collections::HashMap;
use std::error::Error;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use axum::http::header::CONTENT_TYPE;
use hmac::{Hmac, KeyInit, Mac};
use moot_api::{ApiError, ChannelRef, ErrorCode, Role, SendMessage};
use reqwest::redirect::Policy;
use serde_json::Value;
use sha2::Sha256;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::auth::{self, Asks, Browser, Caller, Key};
use crate::ops::{self, Cx, invalid};
use crate::store::{self, Due};
use crate::{App, Server, VERSION, log, text};

/// Says in the channel of an incoming webhook what was posted to it, as its bot.
pub async fn take_in(app: &App, token: &str, body: Result<Vec<u8>, ApiError>, address: IpAddr) -> Result<(), ApiError> {
    let hash = auth::hash(token);
    let hook = app.store.read(move |tx| store::webhook_behind(tx, &hash)).await?.ok_or_else(auth::nothing_here)?;
    if app.limits {
        app.buckets.check_hook(app.id, hook.id)?;
    }
    let posted: Value = serde_json::from_slice(&body?).unwrap_or_default();
    let said = posted.get("text").and_then(Value::as_str);
    let said = said.ok_or_else(|| invalid(r#"Send JSON with a text: {"text": "Hello"}."#).at("text"))?;
    if !hook.is_in {
        // Without its name: the bot may know it no more.
        return Err(ApiError::new(ErrorCode::Forbidden, "The bot of this webhook is not in its channel any more."));
    }
    let caller = Caller { id: hook.user_id, workspace: app.id, role: Role::Member, key: Key::Token(0), used_at: None };
    let cx = Cx { asks: Asks { account: None, caller: Some(caller) }, address, browser: Browser::default() };
    let input = SendMessage {
        channel: ChannelRef::Id(hook.channel_id),
        text: text::cut(&markdown(said)),
        thread_id: None,
        nonce: None,
        file_ids: Vec::new(),
    };
    ops::send_message(app, &cx, input).await.map(drop)
}

/// Slack's links and escapes as Markdown.
fn markdown(text: &str) -> String {
    let (mut made, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, behind)) = rest.split_once('<') {
        made.push_str(before);
        rest = behind;
        match link(behind) {
            Some((url, label, after)) => {
                made.push_str(&format!("[{label}]({url})"));
                rest = after;
            }
            None => made.push('<'),
        }
    }
    made.push_str(rest);
    made.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The address and the name of a link that starts here, behind its `<`, and what stands after it.
fn link(text: &str) -> Option<(&str, &str, &str)> {
    let (inside, after) = text.split_once('>')?;
    let (url, label) = inside.split_once('|')?;
    let is_url = url.starts_with("https://") || url.starts_with("http://");
    (is_url && !label.is_empty() && !inside.contains('<') && !url.contains(char::is_whitespace))
        .then_some((url, label, after))
}

/// A task for each outgoing webhook, by the workspace and the webhook in it: a slow receiver delays nothing else.
#[derive(Debug, Default)]
pub struct Senders(Mutex<HashMap<(i64, i64), JoinHandle<()>>>);

impl Senders {
    /// Those that are there when the server starts.
    pub async fn start_all(&self, server: &Server) {
        for app in server.workspaces() {
            match app.store.read(store::outgoing).await {
                Ok(ids) => ids.into_iter().for_each(|id| self.start(&app, id)),
                Err(e) => log(format_args!("The webhooks of /{} send nothing: {e}", app.address)),
            }
        }
    }

    /// Sends from now on what is due. The made-up team sends nothing to anybody.
    pub fn start(&self, app: &App, id: i64) {
        if app.demo {
            return;
        }
        let (key, app) = ((app.id, id), app.clone());
        let task = tokio::spawn(async move {
            tokio::select! { () = app.stopped() => {}, () = send_all(&app, id) => {} }
        });
        self.lock().insert(key, task);
    }

    /// For one that was deleted: also what it is sending now stops.
    pub fn end(&self, app: &App, id: i64) {
        if let Some(task) = self.lock().remove(&(app.id, id)) {
            task.abort();
        }
    }

    /// Waits until all of them have seen that the server stops.
    pub async fn finished(&self) {
        let all: Vec<_> = self.lock().drain().collect();
        for (_, task) in all {
            let _ = task.await;
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<(i64, i64), JoinHandle<()>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sends the events one after the other, for as long as the webhook is there.
async fn send_all(app: &App, id: i64) {
    let http = reqwest::Client::builder()
        .user_agent(format!("moot/{VERSION}"))
        .timeout(app.times.hook)
        .redirect(Policy::none())
        // Shorter than servers keep one: an event that goes into a connection that is just being closed is one more failure.
        .pool_idle_timeout(std::time::Duration::from_secs(2))
        .build();
    let http = match http {
        Ok(http) => http,
        Err(e) => return log(format_args!("Webhook {id} of /{} sends nothing: {e}", app.address)),
    };
    let mut live = app.store.subscribe();
    // Up to where nothing was found, and how often the event that is due has failed.
    let (mut seen, mut failed) = (0, 0);
    loop {
        // Before it looks: what is written after that wakes it.
        live = live.resubscribe();
        let due = app.store.read(move |tx| store::next_for(tx, id, seen)).await;
        let done = match due {
            Ok(Due::Gone) => return,
            Ok(Due::Nothing { seq }) => {
                seen = seq;
                // An error says that there was more than fits, so there is something too.
                let _ = live.recv().await;
                continue;
            }
            Ok(Due::Skip { seq }) => moved_on(app, id, seq).await,
            Ok(Due::Send { seq, kind, body, url, secret }) => {
                match send(app, &http, (&url, &secret), &kind, body).await {
                    Ok(()) => moved_on(app, id, seq).await,
                    Err(why) => Err(format!("event {seq} did not arrive: {why}")),
                }
            }
            Err(e) => Err(e.to_string()),
        };
        let Err(why) = done else {
            failed = 0;
            continue;
        };
        let tries = app.times.hook_tries;
        let wait = tries[failed.min(tries.len() - 1)];
        failed += 1;
        log(format_args!("Webhook {id} of /{}: {why}. Next try in {} seconds.", app.address, wait.as_secs()));
        sleep(wait).await;
    }
}

async fn moved_on(app: &App, id: i64, seq: i64) -> Result<(), String> {
    app.store.write(move |tx, _| store::move_cursor(tx, id, seq)).await.map_err(|e| e.to_string())
}

/// Posts one event. Why not, without the address: it can have a secret of the receiver in it.
async fn send(
    app: &App,
    http: &reqwest::Client,
    (url, secret): (&str, &str),
    kind: &str,
    body: String,
) -> Result<(), String> {
    let signature = signature(secret, app.clock.now().0 / 1000, &body)?;
    let request = http.post(url).header(CONTENT_TYPE, "application/json").header("x-moot-event", kind);
    let answer = request.header("x-moot-signature", signature).body(body).send().await.map_err(|e| {
        if e.is_timeout() {
            return format!("no answer within {} seconds", app.times.hook.as_secs());
        }
        let e = e.without_url();
        let mut cause: &dyn Error = &e;
        while let Some(deeper) = cause.source() {
            cause = deeper;
        }
        cause.to_string()
    })?;
    // Nobody reads what else it says.
    let status = answer.status();
    if status.is_success() { Ok(()) } else { Err(format!("the answer was {}", status.as_u16())) }
}

/// Shows whoever knows the secret that a body is from moot, and from when.
fn signature(secret: &str, seconds: i64, body: &str) -> Result<String, String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|e| e.to_string())?;
    mac.update(format!("{seconds}.{body}").as_bytes());
    let hex: String = mac.finalize().into_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("t={seconds},v1={hex}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_becomes_markdown() {
        for (slack, markdown) in [
            ("Build 212 passed", "Build 212 passed"),
            ("<https://x|label>", "[label](https://x)"),
            (
                "See <http://ci.example/212?a=1&amp;b=2|build 212>, by <https://x|Mia &amp; Tom>.",
                "See [build 212](http://ci.example/212?a=1&b=2), by [Mia & Tom](https://x).",
            ),
            ("1 &lt; 2 &amp;&amp; 3 &gt; 2", "1 < 2 && 3 > 2"),
            // Once, not twice.
            ("&amp;lt;b&amp;gt;", "&lt;b&gt;"),
            // Nothing else is changed.
            ("<https://x> <!channel> <@U123> *bold* &quot;", "<https://x> <!channel> <@U123> *bold* &quot;"),
            ("<javascript:alert(1)|x>", "<javascript:alert(1)|x>"),
            ("<https://x|> <https://x y|z> < <https://x|a> >", "<https://x|> <https://x y|z> < [a](https://x) >"),
            ("<https://x|<https://y|b>", "<https://x|[b](https://y)"),
            ("<https://x|é🚲", "<https://x|é🚲"),
        ] {
            assert_eq!(super::markdown(slack), markdown, "{slack}");
        }
    }

    /// Worked out with `openssl dgst -sha256 -hmac`, so that it is what a receiver finds.
    #[test]
    fn a_signature() {
        let signed = signature("not-a-real-secret", 1_773_325_800, r#"{"seq":1}"#).unwrap();
        assert_eq!(signed, "t=1773325800,v1=50a9b729d1fb9c2b9fad5d326a6db4aef58b602fc3136f5f463dc28776bb74bc");
    }
}
