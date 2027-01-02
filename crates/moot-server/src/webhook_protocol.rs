//! Webhook messages on both hosts. Authentication, rate limits and the connection belong to the host.
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use moot_api::{ApiError, ChannelRef, Delivered, ErrorCode, May, Role, SendMessage, SentFrom, Time};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::identity::{Caller, Key};
use crate::input::invalid;
use crate::secrets::SIGNING_KEY;
use crate::store::{Delivery, Hook};
use crate::{VERSION, text};

/// Seconds after each failure, repeating the last delay until the event expires.
pub const RETRY_SECONDS: [u64; 5] = [5, 30, 120, 600, 1800];
/// An event older than three days must still get one try before being passed over.
pub const KEPT: i64 = 3 * 86_400_000;

/// After `store::webhook_behind` found the hook, make the call to `message.send` as its bot.
pub fn incoming(workspace: i64, hook: Hook, body: &[u8]) -> Result<(Caller, SendMessage), ApiError> {
    let posted: Value = serde_json::from_slice(body).unwrap_or_default();
    let said = posted.get("text").and_then(Value::as_str);
    let said = said.ok_or_else(|| invalid(r#"Send JSON with a text: {"text": "Hello"}."#).at("text"))?;
    if !hook.is_in {
        // Without its name: the bot may know it no more.
        return Err(ApiError::new(ErrorCode::Forbidden, "The bot of this webhook is not in its channel any more."));
    }
    let bot = Caller::new(hook.user_id, workspace, Role::Member, Key::Token(0), May::Write, None);
    let caller = Caller { is_bot: true, ..bot };
    let input = SendMessage {
        channel: ChannelRef::Id(hook.channel_id),
        text: text::cut(&markdown(said)),
        thread_id: None,
        // For a second try. The senders of Slack send what they like, so one that is no text is none.
        nonce: posted.get("nonce").and_then(Value::as_str).map(str::to_string),
        file_ids: Vec::new(),
    };
    Ok((caller, input))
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
    // A second '<' starts its own candidate. Don't scan the rest of the body again for each one.
    let (inside, end) = text.split_at(text.find(['<', '>'])?);
    let after = end.strip_prefix('>')?;
    let (url, label) = inside.split_once('|')?;
    let is_url = url.starts_with("https://") || url.starts_with("http://");
    (is_url && !label.is_empty() && !url.contains(char::is_whitespace)).then_some((url, label, after))
}

/// The host sends these bytes as they are, only to the destination it checked for this try.
pub struct Post {
    pub headers: [(&'static str, String); 5],
    pub body: String,
}

/// Keep the stored event intact and sign it with the time of this attempt, not the event time.
pub fn outgoing(webhook: i64, delivery: Delivery, open_url: &str, now: Time) -> Result<Post, &'static str> {
    let Delivery { seq, event, workspace, missed, channel, user, secret, .. } = delivery;
    let url = format!("{open_url}/{}", workspace.address);
    let workspace = SentFrom { id: workspace.id, address: workspace.address, name: workspace.name, url };
    let beside = json!(Delivered { workspace, missed, channel, user }).to_string();
    // Two objects become one. The event stays as it was stored.
    let body = format!("{},{}", event.strip_suffix('}').unwrap_or(&event), beside.strip_prefix('{').unwrap_or(&beside));
    let id = format!("{webhook}-{seq}");
    let time = (now.0 / 1000).to_string();
    let signature = signature(&secret, &format!("{id}.{time}.{body}"))?;
    let headers = [
        ("content-type", "application/json".into()),
        ("user-agent", format!("moot/{VERSION}")),
        ("webhook-id", id),
        ("webhook-timestamp", time),
        ("webhook-signature", signature),
    ];
    Ok(Post { headers, body })
}

/// Shows whoever knows the secret that something is from moot: the form of Standard Webhooks.
fn signature(secret: &str, signed: &str) -> Result<String, &'static str> {
    let key = secret.strip_prefix(SIGNING_KEY).and_then(|key| STANDARD.decode(key).ok());
    let key = key.ok_or("broken_key")?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(|_| "broken_key")?;
    mac.update(signed.as_bytes());
    Ok(format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes())))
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
                "See <http://ci.example/212?a=1&amp;b=2|build 212>, by <https://x|Sanne &amp; Daan>.",
                "See [build 212](http://ci.example/212?a=1&b=2), by [Sanne & Daan](https://x).",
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

    #[test]
    fn many_unclosed_links_before_one_valid_link() {
        let prefix = "<".repeat(250_000);
        let text = format!("{prefix}<https://x|last>");
        let result = markdown(&text);
        assert_eq!(result.strip_prefix(&prefix), Some("[last](https://x)"));
    }

    /// Worked out with `openssl dgst -sha256 -mac HMAC -macopt hexkey:…`, so that it is what a receiver finds.
    #[test]
    fn a_signature() {
        let secret = "whsec_not/a/real/key/not/a/real/key/not/a/real/00=";
        let signed = signature(secret, r#"4-812.1773325800.{"seq":812}"#).unwrap();
        assert_eq!(signed, "v1,MBLWbsi3xa5L/pnNwigTmdY8sIiRZ0XuOFVGu2WaNt8=");
        for wrong in ["", "whsec_no key", "not/a/real/key/not/a/real/key/not/a/real/00="] {
            assert!(signature(wrong, "x").is_err(), "{wrong}");
        }
    }
}
