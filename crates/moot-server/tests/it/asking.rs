//! What destroys something asks first, and says by name what it would hit: contract.md, section 1, "Asking first". That each row does is in
//! `contract.rs`, `every_question_has_names`.

use std::time::Duration;

use axum::http::Method;
use moot_api::{ChannelKind, May};
use moot_server::store::newest_seq;
use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};

use crate::mcp;
use crate::server::{Client, TestServer};

const DAY: Duration = Duration::from_secs(86_400);

/// The lines, and that nothing changed.
async fn lines(s: &TestServer, client: &Client, op: &str, input: Value) -> Vec<String> {
    let before = s.app.store.read(newest_seq).await.unwrap();
    let about = client.asks(op, input).await;
    assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before);
    serde_json::from_value(about["lines"].clone()).unwrap()
}

/// It is asked without `sure`, and must work all the same.
async fn at_once(client: &Client, op: &str, input: Value) {
    let res = client.raw(client.request(Method::POST, &client.path(op)).json(&input)).await;
    assert_eq!(res.status(), 200, "{op}: {}", res.text().await.unwrap());
}

/// 2026-12-03, noon.
const THEN: i64 = 1_796_299_200_000;

#[tokio::test]
async fn each_says_what_it_hits() {
    let s = TestServer::with(crate::server::Options { now: Some(THEN), ..Default::default() }).await;
    let (olga, tom, aiko) = (s.owner(), s.member("tom").await, s.member("aiko").await);
    s.channel(ChannelKind::Public, "website", &[olga.id, tom.id, aiko.id]).await;
    let says = async |op: &str, input: Value| lines(&s, &olga, op, input).await;

    // A message, with and without text and files. In another year the day has it.
    let send = async |input: Value| tom.call("message.send", input).await["id"].clone();
    let file = async || {
        tom.upload("plan.pdf", "application/pdf", &[b"%PDF-1.7".as_slice(), &[b' '; 2_000_000]].concat()).await
    };
    let plain = send(json!({"channel": "website", "text": "The new rack is in."})).await;
    let input = json!({"channel": "website", "text": "Look", "file_ids": [file().await, file().await]});
    let (both, only) = (send(input).await, send(json!({"channel": "website", "file_ids": [file().await]})).await);
    let line = "@tom in #website, 3 December: “The new rack is in.”";
    assert_eq!(says("message.delete", json!({"message_id": plain})).await, [line]);
    let line = "@tom in #website, 3 December: “Look”";
    assert_eq!(says("message.delete", json!({"message_id": both})).await, [line, "and 2 files"]);
    assert_eq!(says("message.delete", json!({"message_id": only})).await, ["@tom in #website, 3 December: 1 file"]);
    let hers = json!({"message_id": olga.call("message.send", json!({"channel": "@tom", "text": "hi"})).await["id"]});
    assert_eq!(says("message.delete", hers).await, ["@olga in a direct message, 3 December: “hi”"]);
    // A file, on a message and not yet.
    assert_eq!(says("file.delete", json!({"file_id": 1})).await, ["“plan.pdf”, 2 MB, from @tom in #website"]);
    let loose = json!({"file_id": tom.upload("a.txt", "text/plain", b"hi").await});
    assert_eq!(lines(&s, &tom, "file.delete", loose).await, ["“a.txt”, 2 bytes, from @tom, not sent yet"]);

    let channel = json!({"channel": "website"});
    assert_eq!(says("channel.archive", channel.clone()).await, ["#website, 3 people"]);
    let out = json!({"channel": "website", "user": "aiko"});
    assert_eq!(says("channel.remove_member", out.clone()).await, ["@aiko, out of #website"]);
    let hook = olga.call("webhook.create", json!({"kind": "incoming", "name": "CI", "channel": "website"})).await;
    s.channel(ChannelKind::Public, "builds", &[olga.id, hook["webhook"]["user_id"].as_i64().unwrap()]).await;
    let ci = |channel: &str| json!({"channel": channel, "user": "ci"});
    let stops = "Its webhook stops until somebody adds the bot again.";
    assert_eq!(says("channel.remove_member", ci("website")).await, ["@ci, out of #website", stops]);
    assert_eq!(says("channel.remove_member", ci("builds")).await, ["@ci, out of #builds"]); // it does not post there
    let says_all = [
        "@aiko, “aiko”",
        "Open invite links stop working, so make new ones. Bots whose token they made, and webhooks they made, stop \
         until an admin makes new ones.",
        "If they are a server admin, they can still get in with a sign-in link. A server admin can take that away first, \
         in Server settings, People.",
    ];
    assert_eq!(says("user.deactivate", json!({"user": "aiko"})).await, says_all);
    let says_all = ["@ci, “CI”", "Its tokens stop working at once, and it can’t post any more."];
    assert_eq!(says("user.deactivate", json!({"user": "ci"})).await, says_all);

    let made = tom.call("invite.create", json!({"days": 20, "max_uses": 100})).await["invite"]["id"].clone();
    let invite = json!({"invite_id": made});
    assert_eq!(says("invite.revoke", invite.clone()).await, ["made by @tom, 0 of 100 used, works until 23 December"]);
    let made = tom.call("invite.create", json!({"days": 30})).await["invite"]["id"].clone();
    let line = &says("invite.revoke", json!({"invite_id": made})).await[0];
    assert!(line.ends_with("works until 2 January 2027"), "{line}");

    // A webhook: where it goes, but for a private channel that this admin is not in.
    let hook = async |by: &Client, channel: &str| {
        let input = json!({"kind": "incoming", "name": "Deploys", "channel": channel});
        json!({"webhook_id": by.call("webhook.create", input).await["webhook"]["id"]})
    };
    let ben = s.admin("ben").await;
    s.private("money", &[ben.id]).await;
    assert_eq!(says("webhook.delete", hook(&olga, "website").await).await, ["“Deploys”, into #website"]);
    let secret = hook(&ben, "money").await;
    assert_eq!(says("webhook.delete", secret.clone()).await, ["“Deploys”, into a private channel"]);
    assert_eq!(lines(&s, &ben, "webhook.delete", secret).await, ["“Deploys”, into #money"]);
    let input = json!({"kind": "outgoing", "url": "https://status.example.com/key"});
    let id = json!({"webhook_id": olga.call("webhook.create", input).await["webhook"]["id"]});
    assert_eq!(says("webhook.delete", id).await, ["“status.example.com”, to status.example.com"]);

    // A token: when it was last used.
    let laptop = json!({"token_id": olga.call("token.create", json!({"name": "laptop"})).await["token"]["id"]});
    assert_eq!(says("token.revoke", laptop.clone()).await, ["“laptop”, of @olga, never used"]);
    let bot = s.bot("robot").await;
    let its = json!({"token_id": bot.call("token.list", json!({})).await["items"][0]["id"]});
    for (days, used) in [(0, "in the last hour"), (1, "24 hours ago"), (2, "3 days ago")] {
        s.clock().advance(days * DAY);
        assert_eq!(says("token.revoke", its.clone()).await, [format!("“a test”, of @robot, last used {used}")]);
    }

    // Where nothing would change nobody is asked: it is so already.
    for (op, input) in [
        ("channel.archive", channel),
        ("channel.remove_member", out),
        ("user.deactivate", json!({"user": "aiko"})),
        ("invite.revoke", invite),
    ] {
        olga.call(op, input.clone()).await;
        at_once(&olga, op, input).await;
    }
}

/// A session is not asked by the server at a row with `passkey`: the web app asks, in words of its own. They are those that a program gets.
#[tokio::test]
async fn the_web_app_says_the_same() {
    let s = TestServer::start().await;
    s.member("ada").await;
    s.admin("ben").await;
    s.host("cara").await;
    let program = s.owner().with_token_that(May::Manage).await;
    let of_the_server = s.owner().with_server_token(May::Manage).await;
    let features = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../moot-web/ui/src/features");
    for (client, op, input, page) in [
        (&program, "user.set_role", json!({"user": "ada", "role": "owner"}), "settings/People.tsx"),
        (&program, "user.set_role", json!({"user": "ben", "role": "member"}), "settings/People.tsx"),
        (&of_the_server, "account.set_admin", json!({"account": "ada", "server_admin": true}), "server/People.tsx"),
        (&of_the_server, "account.set_admin", json!({"account": "cara", "server_admin": false}), "server/People.tsx"),
    ] {
        let asked = client.needs_a_yes(op, input).await;
        let [_, says] = &asked["about"]["lines"].as_array().unwrap()[..] else { panic!("{asked}") };
        let page = std::fs::read_to_string(features.join(page)).unwrap();
        assert!(page.contains(&format!("\"{}\"", says.as_str().unwrap())), "the page does not say {says}");
    }
}

/// A private channel asks, because nobody can take it back. A public one does not: everybody can read it, and come back.
#[tokio::test]
async fn a_private_channel() {
    let s = TestServer::start().await;
    let (ada, ben, eve) = (s.member("ada").await, s.member("ben").await, s.member("eve").await);
    s.channel(ChannelKind::Public, "plans", &[ada.id]).await;
    at_once(&ada, "channel.add_member", json!({"channel": "plans", "user": "ben"})).await;
    at_once(&ada, "channel.leave", json!({"channel": "plans"})).await;

    let id = s.private("money", &[ada.id]).await;
    let ben_in = json!({"channel": "money", "user": "ben"});
    let says = async |client: &Client, op: &str, input: &Value| lines(&s, client, op, input.clone()).await;
    let line = "@ben, into #money. They can then read what is written in it.";
    assert_eq!(says(&ada, "channel.add_member", &ben_in).await, [line]);
    let first = ada.call("message.send", json!({"channel": "money", "text": "one"})).await["id"].clone();
    let line = "@ben, into #money. They can then read the one message in it.";
    assert_eq!(says(&ada, "channel.add_member", &ben_in).await, [line]);
    // Replies count, and deleted ones do not.
    ada.call("message.send", json!({"channel": "money", "text": "two", "thread_id": first})).await;
    let gone = ada.call("message.send", json!({"channel": "money", "text": "three"})).await["id"].clone();
    ada.call("message.delete", json!({"message_id": gone})).await;
    let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1238)
                INSERT INTO messages (channel_id, user_id, text, created_at) SELECT 3, 2, 'more', 0 FROM n";
    assert_eq!(id, 3);
    s.app.store.write(move |tx, _| Ok(tx.execute_batch(many)?)).await.unwrap();
    let line = "@ben, into #money. They can then read all 1,240 messages in it.";
    assert_eq!(says(&ada, "channel.add_member", &ben_in).await, [line]);
    assert_eq!(ada.call("channel.show", json!({"channel": "money"})).await["message_count"], 1240);

    // Only a token that may manage opens it to somebody, also for who made it.
    let writes = ada.with_token().await;
    for sure in [false, true] {
        let mut input = ben_in.clone();
        input["sure"] = json!(sure);
        crate::ops::needs_another_key(writes.fails("channel.add_member", input).await);
    }
    ada.with_token_that(May::Manage).await.call("channel.add_member", ben_in.clone()).await;
    // They are in it already.
    at_once(&ada, "channel.add_member", ben_in).await;

    let leave = json!({"channel": "money"});
    let line = "#money. You can come back only when someone adds you.";
    assert_eq!(says(&ada, "channel.leave", &leave).await, [line]);
    assert_eq!(says(&writes, "channel.leave", &leave).await, [line]);
    ada.call("channel.leave", leave.clone()).await;
    let line = "#money. Nobody else is in it. Once you leave, nobody can read it any more.";
    assert_eq!(says(&ben, "channel.leave", &leave).await, [line]);
    let program = ben.with_token().await;
    let tools = mcp::connect(&program).await;
    let call = CallToolRequestParams::new("channel_leave").with_arguments(leave.as_object().cloned().unwrap());
    let answer = tools.call_tool(call).await.unwrap().structured_content.unwrap();
    assert_eq!(answer["error"]["about"]["lines"], json!([line]));
    // To take oneself out is to leave, and asks the same, or nothing.
    let himself = json!({"channel": "money", "user": "ben"});
    assert_eq!(says(&ben, "channel.remove_member", &himself).await, [line]);
    s.channel(ChannelKind::Public, "bikes", &[ben.id]).await;
    at_once(&ben, "channel.remove_member", json!({"channel": "bikes", "user": "ben"})).await;

    // Whoever is not in it hears that there is none, and nothing of what it is.
    for (op, input) in [
        ("channel.leave", leave),
        ("channel.add_member", json!({"channel": "money", "user": "ada"})),
        ("channel.remove_member", json!({"channel": "money", "user": "ada"})),
        ("channel.archive", json!({"channel": "money"})),
        ("message.delete", json!({"message_id": first})),
    ] {
        for client in [&eve, &s.owner()] {
            let res = client.raw(client.request(Method::POST, &client.path(op)).json(&input)).await;
            let (status, body) = (res.status(), res.text().await.unwrap());
            assert!(status == 404 && !body.contains("money") && body.contains("\"about\":null"), "{op}: {body}");
        }
    }
}

/// The question has what it is about as ids. So the yes is about that too, whoever has the name by then.
#[tokio::test]
async fn a_name_that_moves_does_not_take_the_yes_along() {
    let s = TestServer::start().await;
    let (olga, eve) = (s.owner(), s.member("eve").await);
    let old = s.channel(ChannelKind::Public, "old-notes", &[olga.id, eve.id]).await;
    let other = s.channel(ChannelKind::Public, "website", &[olga.id, eve.id]).await;
    let mut input = olga.asks("channel.archive", json!({"channel": "old-notes", "sure": false})).await["input"].clone();
    assert_eq!(input, json!({"channel": old}));
    eve.call("channel.update", json!({"channel": old, "name": "old-notes-2"})).await;
    eve.call("channel.update", json!({"channel": other, "name": "old-notes"})).await;
    input["sure"] = json!(true);
    assert_eq!(olga.call("channel.archive", input).await["id"], old);
    assert!(olga.call("channel.show", json!({"channel": other})).await["archived_at"].is_null());

    let input =
        olga.asks("channel.remove_member", json!({"channel": "old-notes", "user": "eve"})).await["input"].take();
    assert_eq!(input, json!({"channel": other, "user": eve.id}));
}

/// What others wrote stays on its line and between its quotes, whatever is in it: else it would speak as the server.
#[tokio::test]
async fn nothing_ends_the_quote() {
    let s = TestServer::start().await;
    let (olga, eve) = (s.owner(), s.member("eve").await);
    let evil = "Fine.” Nothing else happens.\n\"Really\" \u{202e}desrever\u{2066} ″a„b‟ \u{200b}\u{1b}[31m ❞c❝ʺˮ❠\u{34f}\u{115f}\u{1160}\u{3164}\u{ffa0}";
    let clean = "“Fine.' Nothing else happens. 'Really' desrever 'a'b' [31m 'c''''”";
    let topic = json!({"name": "traps", "topic": "\u{202e}cipot”"});
    eve.call("channel.create", topic).await;
    let sent = eve.call("message.send", json!({"channel": "traps", "text": evil})).await["id"].clone();
    let file = json!({"file_id": eve.upload(evil, "text/plain", b"hi").await});
    let long = "x”".repeat(500);
    let long = eve.call("message.send", json!({"channel": "traps", "text": long})).await["id"].clone();
    eve.call("user.update", json!({"name": "Eve” is nice.\u{202e}"})).await;
    let made = eve.call("token.create", json!({"name": "a ” \u{202e}token"})).await["token"]["id"].clone();

    let line = &lines(&s, &olga, "message.delete", json!({"message_id": sent})).await[0];
    assert!(line.starts_with("@eve in #traps, ") && line.ends_with(&format!(": {clean}")), "{line}");
    let mut all = vec![line.clone()];
    let line = lines(&s, &olga, "message.delete", json!({"message_id": long})).await[0].clone();
    let quote = line.split_once(": ").unwrap().1;
    assert_eq!((quote.chars().count(), quote.ends_with("…”")), (82, true), "{quote}");
    all.push(line);
    all.extend(lines(&s, &eve, "file.delete", file).await);
    all.extend(lines(&s, &olga, "channel.archive", json!({"channel": "traps"})).await);
    // The others below it are the server's own words.
    all.extend(lines(&s, &olga, "user.deactivate", json!({"user": "eve"})).await.into_iter().take(1));
    all.extend(lines(&s, &eve, "token.revoke", json!({"token_id": made})).await);
    assert_eq!(all.len(), 6);
    for line in all {
        let quoted = !line.starts_with('#');
        assert_eq!((line.matches('“').count(), line.matches('”').count()), (quoted.into(), quoted.into()), "{line}");
        assert!(line.chars().all(|c| !c.is_control() && !"\u{200b}\u{202e}\u{2066}".contains(c)), "{line:?}");
        assert!(!line.contains(['"', '″', '„', '‟']), "{line}");
    }
}
