//! What a second call does, by the word of its row: contract.md, section 1, "The same in all three".

use std::sync::Arc;
use std::time::Duration;

use moot_api::{Again, Kind, OPS, Right};
use moot_server::store::Store;
use serde_json::{Value, json};

use crate::provider::{self, through, with_a_passkey};
use crate::server::{Client, TestServer, nothing, sure};
use crate::signing_in::another;

/// Everything that is in a database, but for when a key was last used.
async fn all_of(store: &Arc<Store>) -> String {
    let look = store.read(|tx| {
        let tables =
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'messages_fts%' ORDER BY name";
        let tables: Vec<String> = tx.prepare(tables)?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let mut all = String::new();
        for table in tables {
            let mut rows = tx.prepare(&format!("SELECT * FROM {table}"))?;
            let names: Vec<_> = rows.column_names().map(String::from).collect();
            let mut rows = rows.query([])?;
            while let Some(row) = rows.next()? {
                for (i, name) in names.iter().enumerate().filter(|(_, name)| *name != "last_used_at") {
                    all += &format!("{table}.{name}: {:?}\n", row.get_ref(i)?);
                }
            }
        }
        Ok(all)
    });
    look.await.unwrap()
}

/// Who calls it, with what. It changes something, but for what says so in the test below. A row without a line here fails.
async fn case(id: &str, s: &TestServer, small: &crate::small::Small) -> (Client, Value) {
    let (olga, ada) = (s.owner(), s.member("ada").await);
    s.member("ben").await;
    let plans = json!({"channel": "plans"});
    olga.call("channel.create", json!({"name": "plans"})).await;
    let said = olga.call("message.send", json!({"channel": "plans", "text": "Hello"})).await["id"].clone();
    let with = |more: Value| {
        let mut all = plans.clone();
        all.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        all
    };
    let input = match id {
        "server.set_log" => json!({"log": "push=debug", "for": "15m"}),
        "workspace.create" => json!({"name": "Dock", "address": "dock"}),
        "workspace.delete" | "workspace.restore" => {
            drop(s.workspace("dock").await);
            if id == "workspace.restore" {
                olga.call("workspace.delete", json!({"address": "dock"})).await;
            }
            json!({"address": "dock"})
        }
        "invite.join" => {
            return (s.outside("cara", false).await, s.link(&olga.invite(json!({"max_uses": 1})).await));
        }
        "account.update" => json!({"handle": "olga-k"}),
        "account.sign_in_link" | "auth.logout" | "push.subscribe" => nothing(),
        "account.set_admin" => json!({"account": "ada", "server_admin": true}),
        "account.create_token" => json!({"name": "laptop"}),
        "account.revoke_token" => {
            json!({"token_id": olga.call("account.create_token", json!({"name": "laptop"})).await["token"]["id"]})
        }
        "auth.revoke_session" => {
            let other = olga.with_session().await;
            let list = other.call("auth.list_sessions", nothing()).await;
            let current = list["items"].as_array().unwrap().iter().find(|one| one["current"] == true).unwrap();
            json!({"session_id": current["id"]})
        }
        "passkey.create" => nothing(),
        "passkey.update" | "passkey.delete" => {
            let (_, first, olga) = another(&olga, "First").await;
            let (_, _, olga) = another(&olga, "Second").await;
            let mut input = json!({"passkey_id": first["id"]});
            if id == "passkey.update" {
                input["name"] = json!("Old");
            }
            return (olga, input);
        }
        "provider.connect" => nothing(),
        "provider.disconnect" => {
            let cara = with_a_passkey(s, "cara").await;
            return (through(small, &cara, "provider.start", nothing(), "9").await.1, nothing());
        }
        "message.send" => with(json!({"text": "Hello"})),
        "message.edit" => json!({"message_id": said, "text": "Hello again"}),
        "message.react" => json!({"message_id": said, "emoji": "🎉"}),
        "message.unreact" => {
            olga.call("message.react", json!({"message_id": said, "emoji": "🎉"})).await;
            json!({"message_id": said, "emoji": "🎉"})
        }
        "message.delete" => json!({"message_id": said}),
        "channel.create" => json!({"name": "ideas"}),
        "channel.update" => with(json!({"topic": "What we build next"})),
        "channel.join" => return (ada, plans),
        "channel.leave" => {
            ada.call("channel.join", plans.clone()).await;
            return (ada, plans);
        }
        "channel.add_member" => with(json!({"user": "ada"})),
        "channel.remove_member" => {
            ada.call("channel.join", plans.clone()).await;
            with(json!({"user": "ada"}))
        }
        "channel.mark_read" | "channel.archive" | "typing.start" => plans,
        "channel.set_notify" => with(json!({"notify": "none"})),
        "channel.unarchive" => {
            olga.call("channel.archive", plans.clone()).await;
            plans
        }
        "dm.open" => json!({"users": ["ada"]}),
        "file.upload" => json!({"name": "plan.pdf", "content": "JVBERi0xLjc="}),
        "file.delete" => json!({"file_id": olga.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await}),
        "user.create_bot" => json!({"handle": "stock-bot", "name": "Stock bot"}),
        "user.update" => json!({"status": "At the workshop"}),
        "user.set_role" => json!({"user": "ada", "role": "admin"}),
        "user.deactivate" => json!({"user": "ada"}),
        "user.reactivate" => {
            olga.call("user.deactivate", json!({"user": "ada"})).await;
            json!({"user": "ada"})
        }
        "invite.create" => nothing(),
        "invite.revoke" => json!({"invite_id": olga.call("invite.create", nothing()).await["invite"]["id"]}),
        "workspace.update" => json!({"name": "Harbour"}),
        "token.create" => json!({"name": "laptop"}),
        "token.revoke" => {
            json!({"token_id": olga.call("token.create", json!({"name": "laptop"})).await["token"]["id"]})
        }
        "webhook.create" => with(json!({"kind": "incoming", "name": "Deploys"})),
        "webhook.delete" => {
            let made = olga.call("webhook.create", with(json!({"kind": "incoming", "name": "Deploys"}))).await;
            json!({"webhook_id": made["webhook"]["id"]})
        }
        "push.unsubscribe" => {
            let browser = crate::samples::Browser::at("https://fcm.googleapis.com/fcm/send/olga");
            olga.call("push.keep", browser.input()).await;
            nothing()
        }
        _ => panic!("second.rs has no line for {id}: what does a second call of it do?"),
    };
    (olga, input)
}

#[tokio::test]
async fn it_does_what_the_row_says() {
    for op in OPS.iter().filter(|op| op.kind != Kind::Query) {
        println!("{}", op.id); // shown when it fails
        let (s, small) = provider::server().await;
        let (who, input) = case(op.id, &s, &small).await;
        let call = async || {
            let res = who
                .raw(who.request(axum::http::Method::POST, &who.path(op.id)).json(&sure(op.id, input.clone())))
                .await;
            (res.status().as_u16(), res.json::<Value>().await.unwrap())
        };
        let kept = async || (all_of(&s.server.accounts).await, all_of(&s.app.store).await);
        let actions = async || {
            let count = "SELECT json(count(*)) FROM actions";
            (s.ask(count).await, s.ask_server(count).await)
        };
        let before = actions().await;
        let start = kept().await;
        let first = call().await;
        let after = kept().await;
        // In these cases each change that is only noted for others is to the caller's own things.
        if op.noting != Some(moot_api::Noting::Always) {
            assert_eq!(actions().await, before, "{} is private", op.id);
        }
        // A moment that is written once more shows.
        s.clock().advance(Duration::from_secs(1));
        let second = call().await;
        let end = kept().await;
        if op.right == Right::Browser {
            // Each time it is another question, and nothing is done before somebody says yes to it.
            assert_eq!((first.0, second.0, &end), (403, 403, &start));
            assert!(second.1["error"]["question"].is_string() && second != first);
            continue;
        }
        assert_eq!(first.0, 200, "{first:?}");
        // The others hear that somebody writes, and nothing keeps it.
        assert!(after != start || op.id == "typing.start", "the first one changed nothing");
        match op.again {
            Again::Same => {
                assert_eq!(second, first);
                assert!(end == after, "the second one changed something: {}", difference(&after, &end));
            }
            Again::Refused => {
                let code = second.1["error"]["code"].as_str().unwrap_or_default().to_string();
                assert!(["conflict", "not_found", "unauthorized"].contains(&code.as_str()), "{second:?}");
                assert!(end == after, "it says no, and changed something: {}", difference(&after, &end));
            }
            Again::Another => {
                assert_eq!(second.0, 200, "{second:?}");
                assert!(second.1 != first.1 && end != after, "there is one thing, and not two");
            }
        }
    }
}

/// The first lines that are not the same.
fn difference(before: &(String, String), after: &(String, String)) -> String {
    let lines = |both: &(String, String)| format!("{}{}", both.0, both.1).lines().map(String::from).collect::<Vec<_>>();
    let (before, after) = (lines(before), lines(after));
    let new =
        after.iter().filter(|line| !before.contains(line)).chain(before.iter().filter(|line| !after.contains(line)));
    new.take(5).cloned().collect::<Vec<_>>().join("; ")
}

/// The same changes as above, but this time made to somebody else's things.
async fn to_somebody_else(s: &TestServer, id: &str) -> Value {
    let (owner, ada) = (s.owner(), s.member("ada").await);
    match id {
        "account.sign_in_link" => json!({"account": "ada"}),
        "token.create" | "token.revoke" | "user.update" => {
            let bot = s.bot("stock").await;
            let input = json!({"user": bot.id, "name": "Counter"});
            if id == "token.revoke" {
                json!({"token_id": owner.call("token.create", input).await["token"]["id"]})
            } else {
                input
            }
        }
        "file.delete" => {
            let file = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
            ada.call("message.send", json!({"channel": "general", "file_ids": [file]})).await;
            json!({"file_id": file})
        }
        "message.delete" => {
            let sent = ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
            json!({"message_id": sent["id"]})
        }
        _ => panic!("What does {} do to somebody else?", id),
    }
}

#[tokio::test]
async fn every_change_by_an_admin_is_an_action() {
    use moot_api::{Noting, Scope};

    let own = [
        "auth.revoke_session",
        "account.create_token",
        "account.revoke_token",
        "passkey.create",
        "passkey.delete",
        "provider.connect",
        "provider.disconnect",
        "push.subscribe",
        "invite.join",
    ];
    for op in OPS {
        let id = op.id;
        let Some(noting) = op.noting else {
            if op.kind != Kind::Query && matches!(op.right, Right::Manage | Right::Passkey | Right::Browser) {
                assert!(own.contains(&id), "{id} needs a word for Who did what");
            }
            continue;
        };
        assert!(!own.contains(&id));
        let (s, small) = provider::server().await;
        let (caller, input) = match noting {
            Noting::Always => case(id, &s, &small).await,
            Noting::ForOthers => (s.owner(), to_somebody_else(&s, id).await),
        };
        let (db, list) = match op.scope {
            Scope::Server => (&s.server.accounts, "server.list_actions"),
            Scope::Workspace => (&s.app.store, "workspace.list_actions"),
        };
        let before = caller.call(list, nothing()).await;
        s.nobody().fails(id, input.clone()).await;
        assert_eq!(caller.call(list, nothing()).await, before, "refused: {id}");
        // Force a rollback after the write, just before commit. The same change must still work afterwards.
        let stop = "CREATE TRIGGER stop AFTER INSERT ON actions BEGIN SELECT raise(ABORT, 'stop'); END";
        db.write(move |tx, _| Ok(tx.execute_batch(stop)?)).await.unwrap();
        assert_eq!(caller.fails(id, input.clone()).await.status, 500, "{id}");
        db.write(|tx, _| Ok(tx.execute_batch("DROP TRIGGER stop")?)).await.unwrap();
        assert_eq!(caller.call(list, nothing()).await, before, "rolled back: {id}");
        caller.call(id, input).await;
        let after = caller.call(list, nothing()).await;
        assert_eq!(after["count"], before["count"].as_u64().unwrap() + 1, "{id}");
        assert_eq!(after["items"][0]["op"], id);
        assert_eq!(after["items"][0]["key"], "session");
    }
}
