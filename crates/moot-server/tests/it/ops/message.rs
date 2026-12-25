//! What people write, and how it is read back.

mod send {
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let (mut hers, mut his) = (ada.events().await, ben.events().await);

        let text = "\n\n  Hello **Ben**,\r\n\tthe <b>rack</b>\u{7} is in. \n ";
        let sent = ada.call("message.send", json!({"channel": "#general", "text": text, "nonce": "a 1!"})).await;
        let message = json!({
            "id": 1, "channel_id": s.general, "user_id": ada.id, "text": "  Hello **Ben**,\n\tthe <b>rack</b> is in.",
            "thread_id": null, "nonce": "a 1!", "created_at": s.clock().now(), "edited_at": null, "deleted_at": null,
            "reply_count": 0, "last_reply_at": null, "reply_user_ids": [], "files": [], "reactions": [],
            "mentions": [], "notifies": [],
        });
        assert_eq!(sent, message);
        assert_eq!(ben.call("message.list", json!({"channel": "general"})).await["items"], json!([message]));

        // Both hear the same, and nobody hears more.
        let heard = hers.up_to_now().await;
        assert_eq!(types(&heard), ["message.created"]);
        assert_eq!(heard[0]["data"], json!({"message": message, "thread": null}));
        assert_eq!(his.up_to_now().await, heard);

        // One in a channel that he is not in: he can read it, and hears nothing.
        let other = ada.call("message.send", json!({"channel": "plans", "text": "Next week"})).await;
        assert_eq!((&other["id"], &other["nonce"]), (&json!(2), &json!(null)));
        assert_eq!(ben.call("message.show", json!({"message_id": 2})).await, other);
        assert_eq!(types(&hers.up_to_now().await), ["message.created"]);
        assert!(his.up_to_now().await.is_empty());

        // An edit and a delete find the event by its message.
        let marked = s.ask("SELECT json_group_array(message_id) FROM events WHERE type = 'message.created'").await;
        assert_eq!(marked, json!([1, 2]));
        let least = s.ask("SELECT json_array(count(*)) FROM events WHERE message_id IS NOT NULL").await;
        assert_eq!(least, json!([2]));
    }

    /// Its newest message, and what is unread there.
    #[tokio::test]
    async fn the_channel_knows_its_newest_message() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        for i in 0..101 {
            ada.call("message.send", json!({"channel": "general", "text": i.to_string()})).await;
        }
        for (reader, unread) in [(&ada, 0), (&ben, 100)] {
            let general = reader.call("channel.show", json!({"channel": "general"})).await;
            assert_eq!(
                (&general["last_message_id"], &general["last_message_at"]),
                (&json!(101), &json!(s.clock().now()))
            );
            let me = &general["me"];
            assert_eq!(
                (&me["unread_count"], &me["last_read_id"], &me["counted_to"]),
                (&json!(unread), &json!(0), &json!(101))
            );
            assert_eq!(reader.call("client.boot", nothing()).await["channels"][0], general);
            assert_eq!(reader.call("channel.list", nothing()).await["items"][0], general);
        }

        // Who comes later has nothing to catch up on.
        let cara = s.member("cara").await;
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("message.send", json!({"channel": "plans", "text": "First"})).await;
        let me = cara.call("channel.join", json!({"channel": "plans"})).await["me"].clone();
        assert_eq!(
            (&me["unread_count"], &me["last_read_id"], &me["counted_to"]),
            (&json!(0), &json!(102), &json!(102))
        );
        ada.call("message.send", json!({"channel": "plans", "text": "Second"})).await;
        let plans = cara.call("channel.show", json!({"channel": "plans"})).await;
        assert_eq!((&plans["me"]["unread_count"], &plans["last_message_id"]), (&json!(1), &json!(103)));
    }

    /// The answer was lost, and the client sends it once more.
    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let input = json!({"channel": "plans", "text": "Hello", "nonce": "7f3a"});
        let first = ada.call("message.send", input.clone()).await;
        let mut events = ada.events().await;
        assert_eq!(ada.call("message.send", input.clone()).await, first);
        // Whatever it says now, wherever it goes, and also when nobody can write there any more.
        let elsewhere = json!({"channel": "general", "text": "Bye", "nonce": "7f3a"});
        assert_eq!(ada.with_token().await.call("message.send", elsewhere.clone()).await, first);
        assert!(events.up_to_now().await.is_empty());
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        assert_eq!(ada.call("message.send", input).await, first);
        // It is hers. The same one by Ben is another message.
        assert_eq!(ben.call("message.send", elsewhere).await["id"], 2);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM messages").await, json!([2]));
    }

    #[tokio::test]
    async fn refused() {
        let input = json!({"channel": "general", "text": "Hello"});
        refused_without_a_session("message.send", input).await;
        hidden_from_outsiders("message.send", json!({"text": "Hello"})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let mut events = ada.events().await;
        let input = json!({"channel": "plans", "text": "Hello"});
        for client in [&ben, &s.owner(), &s.bot("bot").await] {
            let e = client.fails("message.send", input.clone()).await;
            assert_eq!(e.code, "forbidden");
            is(e, 403, "Join #plans first.");
        }
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        let e = ada.fails("message.send", input).await;
        assert_eq!(e.code, "conflict");
        is(e, 409, "#plans is archived.");
        assert_eq!(types(&events.up_to_now().await), ["channel.archived"]);
        assert_eq!(ada.call("message.list", json!({"channel": "plans"})).await["items"], json!([]));
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("message.send", json!({"text": "Hello"})).await;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        let nonce = "Use 1 to 64 letters, numbers and signs.";
        for (field, value, message) in [
            ("text", json!(null), "Write something first."),
            ("text", json!(" \r\n\t\u{0} "), "Write something first."),
            ("text", json!("é".repeat(8001)), "Use at most 8000 characters."),
            ("nonce", json!(""), nonce),
            ("nonce", json!("a".repeat(65)), nonce),
            ("nonce", json!("é"), nonce),
            ("nonce", json!("a\n"), nonce),
        ] {
            let mut input = json!({"channel": "general", "text": "Hello"});
            input[field] = value;
            let e = ada.fails("message.send", input).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), Some(field));
        }
        // Replies come with M2 and files with M3. Until then nobody may think that they were sent.
        for (field, value) in [("thread", json!(1)), ("files", json!([])), ("text", json!(5)), ("nonce", json!(5))] {
            let mut input = json!({"channel": "general", "text": "Hello"});
            input[field] = value;
            let e = ada.fails("message.send", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None), "{field}");
        }
        assert!(events.up_to_now().await.is_empty());

        // As long as it may be. White space around it does not count.
        let long = format!("\n{} \n", "é".repeat(8000));
        let input = json!({"channel": "general", "text": long, "nonce": "~".repeat(64)});
        assert_eq!(ada.call("message.send", input).await["text"], "é".repeat(8000));
    }
}

mod list {
    use serde_json::{Value, json};

    use crate::ops::{hidden_from_outsiders, no_such_channel, refused_without_a_session};
    use crate::server::{Client, TestServer};

    /// The ids of a page, and whether there are older and newer ones.
    async fn page(client: &Client, input: Value) -> (Vec<i64>, bool, bool) {
        let page = client.call("message.list", input).await;
        let ids: Vec<_> = page["items"].as_array().unwrap().iter().map(|m| m["id"].as_i64().unwrap()).collect();
        let (older, newer) = (page["has_older"] == true, page["has_newer"] == true);
        assert_eq!((&page["count"], &page["truncated"]), (&json!(ids.len()), &json!(older || newer)));
        assert_eq!(page["root"], json!(null));
        (ids, older, newer)
    }

    /// Messages 1 to 9 in turns: the odd ones in `general`, the even ones in `plans`.
    async fn nine(s: &TestServer) -> Client {
        let ada = s.member("ada").await;
        ada.call("channel.create", json!({"name": "plans"})).await;
        for id in 1..=9 {
            let channel = if id % 2 == 1 { "general" } else { "plans" };
            let sent = ada.call("message.send", json!({"channel": channel, "text": format!("Message {id}")})).await;
            assert_eq!(sent["id"], id);
        }
        ada
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = nine(&s).await;
        let mut events = ada.events().await;
        let all = vec![1, 3, 5, 7, 9];
        for (part, ids, older, newer) in [
            (json!({}), all.clone(), false, false),
            (json!({"limit": 5}), all.clone(), false, false),
            (json!({"limit": 2}), vec![7, 9], true, false),
            (json!({"before": 7}), vec![1, 3, 5], false, true),
            (json!({"before": 7, "limit": 2}), vec![3, 5], true, true),
            (json!({"before": 1}), vec![], false, true),
            (json!({"before": 100, "limit": 1}), vec![9], true, false),
            (json!({"after": 3}), vec![5, 7, 9], true, false),
            (json!({"after": 3, "limit": 2}), vec![5, 7], true, true),
            (json!({"after": 9}), vec![], true, false),
            (json!({"after": 0, "limit": 1}), vec![1], false, true),
            // The newer half is the smaller one.
            (json!({"around": 5, "limit": 3}), vec![3, 5, 7], true, true),
            (json!({"around": 5, "limit": 2}), vec![5, 7], true, true),
            (json!({"around": 5, "limit": 1}), vec![5], true, true),
            // One in the other channel, and none at all.
            (json!({"around": 4, "limit": 2}), vec![3, 5], true, true),
            (json!({"around": 99, "limit": 4}), vec![7, 9], true, false),
            (json!({"around": 0, "limit": 4}), vec![1, 3], false, true),
            (json!({"around": 0, "limit": 1}), vec![], false, true),
            (json!({"before": i64::MIN}), vec![], false, true),
            (json!({"after": i64::MAX}), vec![], true, false),
        ] {
            let mut input = part;
            input["channel"] = json!("general");
            assert_eq!(page(&ada, input.clone()).await, (ids, older, newer), "{input}");
        }

        // Who is not in the channel reads the same, and a bot too.
        for client in [s.owner(), s.bot("bot").await] {
            assert_eq!(page(&client, json!({"channel": "plans", "limit": 3})).await, (vec![4, 6, 8], true, false));
        }
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn as_many_as_asked_for() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        assert_eq!(page(&ada, json!({"channel": "general"})).await, (vec![], false, false));
        for i in 0..201 {
            ada.call("message.send", json!({"channel": "general", "text": i.to_string()})).await;
        }
        for (asked, limit) in [(json!(null), 50), (json!(200), 200), (json!(4_000_000_000_u32), 200)] {
            let page = ada.call("message.list", json!({"channel": "general", "limit": asked})).await;
            assert_eq!(
                (&page["limit"], &page["count"], &page["has_older"]),
                (&json!(limit), &json!(limit), &json!(true))
            );
            assert_eq!(page["items"][limit - 1]["id"], 201);
        }
    }

    /// contract.md, section 6: a message shows when it is not deleted, or when it has replies. Replies are not in the channel.
    #[tokio::test]
    async fn only_what_shows() {
        let s = TestServer::start().await;
        let ada = nine(&s).await;
        let change = s.app.store.write(|tx, _| {
            tx.execute_batch(
                "UPDATE messages SET thread_id = 1 WHERE id = 5;
                 UPDATE messages SET deleted_at = 1, text = '', reply_count = 1 WHERE id = 1;
                 UPDATE messages SET deleted_at = 1, text = '' WHERE id IN (3, 9);",
            )?;
            Ok(())
        });
        change.await.unwrap();
        assert_eq!(page(&ada, json!({"channel": "general"})).await, (vec![1, 7], false, false));
        assert_eq!(page(&ada, json!({"channel": "general", "before": 7})).await, (vec![1], false, true));
        assert_eq!(page(&ada, json!({"channel": "general", "after": 7})).await, (vec![], true, false));
        for (id, shows) in [(1, true), (3, false), (5, true), (7, true), (9, false)] {
            let input = json!({"message_id": id});
            if shows {
                assert_eq!(ada.call("message.show", input).await["id"], id);
            } else {
                assert_eq!(ada.fails("message.show", input).await.status, 404);
            }
        }
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("message.list", json!({"channel": "general"})).await;
        hidden_from_outsiders("message.list", json!({})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("message.list", json!({})).await;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (input, message, field) in [
            (json!({"before": 1, "after": 1}), "Use one of before, after and around.", None),
            (json!({"before": 1, "around": 1}), "Use one of before, after and around.", None),
            (json!({"after": 1, "around": 1}), "Use one of before, after and around.", None),
            (json!({"limit": 0}), "Ask for 1 or more.", Some("limit")),
        ] {
            let mut input = input;
            input["channel"] = json!("general");
            let e = ada.fails("message.list", input).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), field);
        }
        for input in [json!({"thread": 1}), json!({"before": "x"}), json!({"limit": -1})] {
            let mut input = input;
            input["channel"] = json!("general");
            let e = ada.fails("message.list", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None));
        }
    }
}

mod show {
    use serde_json::json;

    use crate::ops::{is, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ada.call("channel.create", json!({"name": "plans"})).await;
        let sent = ada.call("message.send", json!({"channel": "plans", "text": "Hello"})).await;
        let mut events = ada.events().await;
        for client in [ada.clone(), s.owner(), s.bot("bot").await] {
            assert_eq!(client.call("message.show", json!({"message_id": 1})).await, sent);
        }
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("message.show", json!({"message_id": 1})).await;

        // One in a private channel is as gone as one that never was.
        let s = TestServer::start().await;
        let ben = s.member("ben").await;
        let secret = s.private("secret", &[ben.id]).await;
        let sent = ben.call("message.send", json!({"channel": secret, "text": "Hello"})).await;
        assert_eq!(ben.call("message.show", json!({"message_id": sent["id"]})).await, sent);
        for client in [s.member("ada").await, s.admin("cleo").await, s.owner(), s.bot("bot").await] {
            let hidden = client.fails("message.show", json!({"message_id": sent["id"]})).await;
            assert_eq!(hidden, client.fails("message.show", json!({"message_id": 999})).await);
            assert_eq!(hidden.code, "not_found");
            is(hidden, 404, "That message is gone.");
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for input in [nothing(), json!({"message_id": "1"}), json!({"message_id": 1, "channel": "general"})] {
            let e = ada.fails("message.show", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None));
        }
        for id in [0, -1, 999] {
            is(ada.fails("message.show", json!({"message_id": id})).await, 404, "That message is gone.");
        }
    }
}
