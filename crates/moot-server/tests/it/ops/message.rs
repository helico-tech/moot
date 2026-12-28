//! What people write, and how it is read back.

mod send {
    use std::time::Duration;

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
            "named_user_ids": [], "for_user_ids": [],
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
            let general = reader.channel(json!("general")).await;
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

    /// contract.md, section 6, "Who a message is for": the active people of the channel, never the author.
    #[tokio::test]
    async fn who_it_is_for() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let (bot, gus) = (s.bot("bot").await, s.gone("gus").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        bot.call("channel.join", json!({"channel": "plans"})).await;
        let mut events = ben.events().await;

        // Cara is not in it, Gus is gone, and nobody is called zoe.
        for (text, who) in [
            ("hi @Ben, @ben and @cara @gus @zoe", vec![ben.id]),
            ("@bot `@ben` @ada", vec![bot.id]),
            ("@channel now", vec![ben.id]),
            ("@channel and @bot", vec![ben.id, bot.id]),
            ("nobody", vec![]),
        ] {
            let sent = ada.call("message.send", json!({"channel": "plans", "text": text})).await;
            assert_eq!((&sent["named_user_ids"], &sent["for_user_ids"]), (&json!(who), &json!(who)), "{text}");
            assert_eq!(cara.call("message.show", json!({"message_id": sent["id"]})).await, sent);
            assert_eq!(events.next("message.created").await["data"]["message"], sent);
        }
        let list = ben.call("message.list", json!({"channel": "plans", "limit": 1, "before": 5})).await;
        assert_eq!(list["items"][0]["named_user_ids"], json!([ben.id, bot.id]));
        let reasons =
            "SELECT json_group_array(json_array(message_id, reason)) FROM mentions WHERE user_id = (SELECT id FROM users
             WHERE handle = 'ben')";
        assert_eq!(s.ask(reasons).await, json!([[1, "user"], [3, "channel"], [4, "channel"]]));
        let both = json!({"channel": "plans", "text": "@channel, @ben too"});
        ada.call("message.send", both).await;
        assert_eq!(s.ask(reasons).await[3], json!([6, "user"]));

        // Who comes later was not named then, and Gus gets nothing in the channel that he was in.
        cara.call("channel.join", json!({"channel": "plans"})).await;
        assert_eq!(cara.call("message.show", json!({"message_id": 1})).await["named_user_ids"], json!([ben.id]));
        let all = ada.call("message.send", json!({"channel": "general", "text": "@channel @gus"})).await;
        assert_eq!(all["named_user_ids"], json!([s.owner().id, ben.id, cara.id]));
        assert!(!all["for_user_ids"].as_array().unwrap().contains(&json!(gus.id)));
    }

    /// contract.md, section 6, "Unread and mention counts".
    #[tokio::test]
    async fn the_channel_counts_what_is_for_me() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let counts = async |of: &crate::server::Client| {
            let me = of.call("channel.show", json!({"channel": "general"})).await["me"].clone();
            [me["unread_count"].as_u64().unwrap(), me["mention_count"].as_u64().unwrap()]
        };
        for text in ["@ben one", "two", "@channel three"] {
            ada.call("message.send", json!({"channel": "general", "text": text})).await;
        }
        assert_eq!((counts(&ada).await, counts(&ben).await, counts(&cara).await), ([0, 0], [3, 2], [3, 1]));
        assert_eq!(ben.call("client.boot", nothing()).await["channels"][0]["me"]["mention_count"], 2);
        let place = ben.call("channel.mark_read", json!({"channel": "general", "message_id": 1})).await;
        assert_eq!((&place["unread_count"], &place["mention_count"]), (&json!(2), &json!(1)));

        // It stops at 100.
        for _ in 0..101 {
            ada.call("message.send", json!({"channel": "general", "text": "@cara"})).await;
        }
        assert_eq!((counts(&ben).await, counts(&cara).await), ([100, 1], [100, 100]));
    }

    /// A reply is in the thread of its root, and what the root shows of that follows.
    #[tokio::test]
    async fn a_reply() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("message.send", json!({"channel": "general", "text": "Lunch?"})).await;
        let mut events = ben.events().await;
        let reply = async |client: &crate::server::Client, thread: i64| {
            s.clock().advance(Duration::from_secs(1));
            client
                .call(
                    "message.send",
                    json!({"channel": "general", "text": "Yes", "thread_id": thread, "nonce": thread.to_string()}),
                )
                .await
        };

        // A reply to a reply goes to the root.
        for (id, client, to, users) in [
            (2, &ben, 1, json!([ben.id])),
            (3, &ada, 2, json!([ada.id, ben.id])),
            (4, &ben, 3, json!([ben.id, ada.id])),
        ] {
            let sent = reply(client, to).await;
            assert_eq!((&sent["id"], &sent["thread_id"], &sent["reply_count"]), (&json!(id), &json!(1), &json!(0)));
            let thread =
                json!({"id": 1, "reply_count": id - 1, "last_reply_at": sent["created_at"], "reply_user_ids": users});
            assert_eq!(events.next("message.created").await["data"], json!({"message": sent, "thread": thread}));
            let root = ada.call("message.show", json!({"message_id": 1})).await;
            for (key, value) in thread.as_object().unwrap() {
                assert_eq!(&root[key], value);
            }
        }
        // The same one again counts once.
        assert_eq!(reply(&ben, 1).await["id"], 2);
        assert_eq!(ada.call("message.show", json!({"message_id": 1})).await["reply_count"], 3);

        // It is not in the channel, and nobody has something unread there. For who is in the thread it counts.
        let list = ada.call("message.list", json!({"channel": "general"})).await;
        assert_eq!((&list["count"], &list["items"][0]["reply_count"]), (&json!(1), &json!(3)));
        let general = ada.call("channel.show", json!({"channel": "general"})).await;
        assert_eq!((&general["last_message_id"], &general["me"]["counted_to"]), (&json!(4), &json!(4)));
        assert_eq!((&general["me"]["unread_count"], &general["me"]["mention_count"]), (&json!(0), &json!(2)));
    }

    /// contract.md, section 6, "Who a message is for", the reason `thread`, and "Unread and mention counts".
    #[tokio::test]
    async fn the_people_of_a_thread() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let (dan, eve, bot) = (s.member("dan").await, s.member("eve").await, s.bot("bot").await);
        bot.call("channel.join", json!({"channel": "general"})).await;
        let say = async |client: &crate::server::Client, text: &str, thread: Option<i64>| {
            client.call("message.send", json!({"channel": "general", "text": text, "thread_id": thread})).await
        };
        let place = async |client: &crate::server::Client| {
            let me = client.call("channel.show", json!({"channel": "general"})).await["me"].clone();
            (
                me["unread_count"].as_i64().unwrap(),
                me["mention_count"].as_i64().unwrap(),
                me["unread_thread_ids"].clone(),
            )
        };
        let for_whom =
            |message: &serde_json::Value| (message["named_user_ids"].clone(), message["for_user_ids"].clone());

        // The root's author, and whoever is named there. Not everybody because of an @channel.
        say(&ada, "@ben look, and @channel too", None).await;
        assert_eq!(for_whom(&say(&cara, "one", Some(1)).await), (json!([]), json!([ada.id, ben.id])));
        // Whoever has written in it, a bot too, and whoever is named in a reply.
        say(&bot, "two", Some(1)).await;
        let named = say(&ada, "@dan three", Some(1)).await;
        assert_eq!(for_whom(&named), (json!([dan.id]), json!([ben.id, cara.id, dan.id, bot.id])));
        let all = json!([ada.id, cara.id, dan.id, bot.id]);
        assert_eq!(for_whom(&say(&ben, "four", Some(1)).await), (json!([]), all));
        assert_eq!(place(&eve).await, (1, 1, json!([])));
        assert_eq!(place(&dan).await, (1, 3, json!([1])));

        // The first reason that fits.
        let both = say(&ada, "@channel, @ben", Some(1)).await;
        assert_eq!(both["named_user_ids"].as_array().unwrap().len(), 5, "the owner, Ben, Cara, Dan and Eve");
        let reasons = "SELECT json_group_object(handle, reason) FROM (SELECT handle, reason FROM mentions JOIN users ON users.id = user_id
                       WHERE message_id = 6 AND handle IN ('ben', 'cara', 'eve', 'bot'))";
        let expected = json!({"ben": "user", "cara": "channel", "eve": "channel", "bot": "thread"});
        assert_eq!(s.ask(reasons).await, expected);

        // Who has taken back their only reply has nothing to do with it any more.
        cara.call("message.delete", json!({"message_id": 2})).await;
        assert_eq!(for_whom(&say(&bot, "six", Some(1)).await).1, json!([ada.id, ben.id, dan.id]));

        // An edit works it out again. The root is somebody's also when it is deleted, and those that it named are not.
        let edited = ada.call("message.edit", json!({"message_id": 4, "text": "@eve three"})).await;
        assert_eq!(for_whom(&edited), (json!([eve.id]), json!([ben.id, eve.id, bot.id])));
        ada.call("message.delete", json!({"message_id": 1})).await;
        assert_eq!(for_whom(&say(&bot, "seven", Some(1)).await).1, json!([ada.id, ben.id, eve.id]));

        // Which threads: after my mark, and only those that are for me.
        for (id, text) in [(9, "another"), (10, "a third"), (11, "a fourth")] {
            assert_eq!(say(&ada, text, None).await["id"], id);
        }
        for thread in [11, 9, 9, 10] {
            say(&ben, "hm", Some(thread)).await;
        }
        assert_eq!(place(&ada).await.2, json!([1, 9, 10, 11]));
        let boot = ada.call("client.boot", nothing()).await;
        assert_eq!(boot["channels"][0]["me"]["unread_thread_ids"], json!([1, 9, 10, 11]));
        let marked = ada.call("channel.mark_read", json!({"channel": "general", "message_id": 12})).await;
        assert_eq!((&marked["unread_thread_ids"], &marked["mention_count"]), (&json!([9, 10]), &json!(3)));
        assert_eq!(place(&cara).await.2, json!([1]), "what was said before she took hers back");
    }

    /// A thread that is not in this channel, or whose root is gone.
    #[tokio::test]
    async fn no_such_thread() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let secret = s.private("secret", &[ben.id]).await;
        ben.call("message.send", json!({"channel": secret, "text": "Psst"})).await;
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        ada.call("message.delete", json!({"message_id": 2})).await;
        let mut events = ada.events().await;
        for thread in [1, 2, 0, -1, 999] {
            for op in ["message.send", "message.list"] {
                let mut input = json!({"channel": "general", "thread_id": thread});
                if op == "message.send" {
                    input["text"] = json!("Hello");
                }
                is(ada.fails(op, input).await, 404, "That message is gone.");
            }
        }
        assert!(events.up_to_now().await.is_empty());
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
        // Also with a token, with the channel by its id, and with white space that does not count.
        let same = json!({"channel": first["channel_id"], "text": "Hello \r\n", "nonce": "7f3a"});
        assert_eq!(ada.with_token().await.call("message.send", same).await, first);
        assert!(events.up_to_now().await.is_empty());
        // Another text, another channel, a thread: nothing is written, and she hears which one has it.
        for (field, value) in
            [("text", json!("Bye")), ("channel", json!("general")), ("thread_id", first["id"].clone())]
        {
            let mut other = input.clone();
            other[field] = value;
            let e = ada.fails("message.send", other).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (409, "conflict", Some("nonce")), "{field}");
            assert_eq!(e.message, "You used this nonce for message 1, and that is another one.");
        }
        assert!(events.up_to_now().await.is_empty());
        // It is hers. The same one by Ben is another message.
        let his = json!({"channel": "general", "text": "Bye", "nonce": "7f3a"});
        assert_eq!(ben.call("message.send", his).await["id"], 2);

        // Whatever it says now, and also when it is gone or nobody can write there any more.
        let edited = ada.call("message.edit", json!({"message_id": 1, "text": "Hello, all"})).await;
        assert_eq!(ada.call("message.send", input.clone()).await, edited);
        assert_eq!(
            ada.fails("message.send", json!({"channel": "general", "text": "Hello", "nonce": "7f3a"})).await.status,
            409
        );
        ada.call("message.delete", json!({"message_id": 1})).await;
        let deleted = ada.call("message.send", input.clone()).await;
        assert_eq!((&deleted["id"], &deleted["text"]), (&json!(1), &json!("")));
        assert!(deleted["deleted_at"].is_i64());
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        assert_eq!(ada.call("message.send", input).await, deleted);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM messages").await, json!([2]));
    }

    /// `@ben` is the direct message of the two. The first message to him makes it, as `dm.open` would.
    #[tokio::test]
    async fn to_a_person() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let (mut his, mut others) = (ben.events().await, cara.events().await);
        let input = json!({"channel": "@ben", "text": "It is out.", "nonce": "7f3a"});
        let first = ada.call("message.send", input.clone()).await;
        assert_eq!(ada.call("message.send", input).await, first, "a second try with the same nonce");
        assert_eq!(types(&his.up_to_now().await), ["channel.created", "read.updated", "message.created"]);
        for (client, channel) in [(&ben, "@ada"), (&ada, " @Ben "), (&ada, "@ben")] {
            let sent = client.call("message.send", json!({"channel": channel, "text": "Good."})).await;
            assert_eq!(sent["channel_id"], first["channel_id"], "{channel}");
        }
        assert_eq!(types(&his.up_to_now().await), ["message.created"; 3]);
        assert_eq!(ada.call("dm.open", json!({"users": ["ben"]})).await["id"], first["channel_id"]);
        assert!(others.up_to_now().await.is_empty());
        // To oneself: notes. And a bot does it with its token.
        let note = ada.call("message.send", json!({"channel": "@ada", "text": "Milk"})).await;
        assert_eq!(ada.call("channel.show", json!({"channel": "@ada"})).await["member_ids"], json!([ada.id]));
        assert_ne!(note["channel_id"], first["channel_id"]);
        s.bot("bot").await.call("message.send", json!({"channel": "@ben", "text": "Beep"})).await;

        // Nobody is called so, and one who has gone: nothing is made.
        let gus = s.gone("gus").await;
        let channels = async || s.ask("SELECT json(count(*)) FROM channels").await;
        let before = channels().await;
        for (channel, status, why) in [
            ("@nobody", 404, "That person doesn’t exist."),
            ("@", 404, "That person doesn’t exist."),
            ("@@ben", 404, "That person doesn’t exist."),
            ("@gus", 409, "gus is deactivated."),
        ] {
            is(ada.fails("message.send", json!({"channel": channel, "text": "Hello?"})).await, status, why);
        }
        // One that is refused makes no direct message either.
        let input = json!({"channel": "@cara", "text": "Look", "file_ids": [999]});
        assert_eq!(ada.fails("message.send", input).await.status, 404);
        assert_eq!(channels().await, before);
        assert!(others.up_to_now().await.is_empty());
        // Nor does the nonce of another message.
        let input = json!({"channel": "@cara", "text": "It is out.", "nonce": "7f3a"});
        let e = ada.fails("message.send", input).await;
        assert_eq!((e.status, e.field.as_deref()), (409, Some("nonce")));
        assert_eq!(channels().await, before);
        // What there was before somebody went stays open.
        let back = "UPDATE users SET deactivated_at = NULL WHERE handle = 'gus'";
        s.app.store.write(move |tx, _| Ok(tx.execute(back, [])?)).await.unwrap();
        ada.call("message.send", json!({"channel": "@gus", "text": "Hello?"})).await;
        let (id, now) = (gus.id, s.clock().now());
        s.app.store.write(move |tx, _| moot_server::store::deactivate(tx, id, now)).await.unwrap();
        ada.call("message.send", json!({"channel": "@gus", "text": "Bye"})).await;
    }

    /// A reply, by the id of any message of its thread, and also when nothing of that shows any more.
    #[tokio::test]
    async fn twice_in_a_thread() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for text in ["One", "Two"] {
            ada.call("message.send", json!({"channel": "general", "text": text})).await;
        }
        let reply = |thread: i64| json!({"channel": "general", "text": "Yes", "thread_id": thread, "nonce": "a"});
        let first = ada.call("message.send", reply(1)).await;
        for thread in [1, 3] {
            assert_eq!(ada.call("message.send", reply(thread)).await, first, "{thread}");
        }
        let in_no_thread = json!({"channel": "general", "text": "Yes", "nonce": "a"});
        for other in [reply(2), reply(999), in_no_thread] {
            let e = ada.fails("message.send", other.clone()).await;
            assert_eq!((e.status, e.field.as_deref()), (409, Some("nonce")), "{other}");
        }
        for id in [3, 1] {
            ada.call("message.delete", json!({"message_id": id})).await;
        }
        assert_eq!(ada.call("message.send", reply(1)).await["id"], 3);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM messages").await, json!([3]));
    }

    #[tokio::test]
    async fn twice_with_files() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let up = async |client: &crate::server::Client, name: &str| client.upload(name, "text/plain", b"hi").await;
        let (a, b, c) = (up(&ada, "a.txt").await, up(&ada, "b.txt").await, up(&ada, "c.txt").await);
        let his = up(&ben, "d.txt").await;
        let send = |files: &[i64]| json!({"channel": "general", "text": "Two", "file_ids": files, "nonce": "a"});
        let refused = async |files: &[i64]| {
            let e = ada.fails("message.send", send(files)).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (409, "conflict", Some("nonce")), "{files:?}");
        };
        let first = ada.call("message.send", send(&[a, b])).await;
        assert_eq!(ada.call("message.send", send(&[a, b])).await, first);
        for files in [&[a][..], &[], &[a, b, c], &[a, c]] {
            refused(files).await;
        }
        // One of them is deleted, and that is no edit: the same command is still the same message.
        ada.call("file.delete", json!({"file_id": b})).await;
        let now = ada.call("message.send", send(&[a, b])).await;
        assert_eq!((&now["id"], now["files"].as_array().unwrap().len()), (&first["id"], 1));
        refused(&[a, b, c]).await;
        refused(&[b]).await;
        // Of a file of somebody else nobody learns whether it is there: it could not have been sent.
        for unknown in [his, 999] {
            assert_eq!(ada.call("message.send", send(&[a, b, unknown])).await, now);
        }
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM messages").await, json!([1]));
        assert_eq!(ada.call("file.show", json!({"file_id": c})).await["message_id"], json!(null));
    }

    #[tokio::test]
    async fn two_at_the_same_moment() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        let one = |text: &str| ada.call("message.send", json!({"channel": "general", "text": text, "nonce": text}));
        for text in ["a", "b", "c", "d"] {
            let (first, second) = tokio::join!(one(text), one(text));
            assert_eq!(first, second);
        }
        assert_eq!(types(&events.up_to_now().await), ["message.created"; 4]);
        // Two that differ: one of them is written, and the other one says so.
        let both = ["x", "y"].map(|text| {
            let request = ada.request(axum::http::Method::POST, "/test/api/v1/message.send");
            ada.raw(request.json(&json!({"channel": "general", "text": text, "nonce": "e"})))
        });
        let [x, y] = both;
        let (x, y) = tokio::join!(x, y);
        let mut statuses = [x.status().as_u16(), y.status().as_u16()];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 409]);
    }

    /// The nonce of a message does not lead back into a private channel.
    #[tokio::test]
    async fn twice_from_outside() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "money", "kind": "private"})).await;
        let member = json!({"channel": "money", "user": "ben"});
        ada.call("channel.add_member", member.clone()).await;
        let first = ben.call("message.send", json!({"channel": "money", "text": "Secret", "nonce": "7f3a"})).await;
        ada.call("channel.remove_member", member.clone()).await;
        let again = json!({"channel": first["channel_id"], "text": "Secret", "nonce": "7f3a"});
        is(
            ben.fails("message.send", again.clone()).await,
            404,
            "This conversation doesn’t exist, or you’re not in it.",
        );
        let elsewhere = json!({"channel": "general", "text": "Bye", "nonce": "7f3a"});
        assert_eq!(ben.fails("message.send", elsewhere).await.status, 409);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM messages").await, json!([1]));
        ada.call("channel.add_member", member).await;
        assert_eq!(ben.call("message.send", again).await, first);
    }

    #[tokio::test]
    async fn with_files() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut files = Vec::new();
        for i in 1..=12 {
            files.push(ada.upload(&format!("{i}.txt"), "text/plain", format!("{i}").as_bytes()).await);
        }
        let of = |files: &[i64]| json!({"channel": "general", "file_ids": files});
        let e = ada.fails("message.send", of(&files[..11])).await;
        assert_eq!((e.status, e.message.as_str()), (400, "You can add 10 files at a time."));
        assert_eq!(e.field.as_deref(), Some("file_ids"));

        // Only files: then nobody has to write something. They stand in the order in which she names them.
        let mut events = ben.events().await;
        let named: Vec<_> = files[..10].iter().rev().copied().collect();
        let mut input = of(&named);
        input["nonce"] = json!("a");
        let sent = ada.call("message.send", input.clone()).await;
        assert_eq!((&sent["text"], sent["files"].as_array().unwrap().len()), (&json!(""), 10));
        for (file, i) in sent["files"].as_array().unwrap().iter().zip((1..=10).rev()) {
            assert_eq!((&file["name"], &file["message_id"]), (&json!(format!("{i}.txt")), &sent["id"]));
            assert_eq!(file["url"], format!("/test/files/{}/{i}.txt", file["id"]));
        }
        assert_eq!(events.next("message.created").await["data"]["message"], sent);
        assert_eq!(ben.call("message.show", json!({"message_id": sent["id"]})).await, sent);
        assert_eq!(ben.call("message.list", json!({"channel": "general"})).await["items"], json!([sent]));
        // The answer was lost: the same once more is no new one.
        assert_eq!(ada.call("message.send", input).await, sent);

        // Not one that is sent already, that is not hers, that is not there or that she names twice. Then nothing is sent.
        let his = ben.upload("his.txt", "text/plain", b"his").await;
        for wrong in [files[0], his, 999, 0, files[10]] {
            let e = ada.fails("message.send", of(&[files[10], wrong])).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "not_found", "That file is gone."));
            assert_eq!(e.field.as_deref(), Some("file_ids"));
        }
        assert!(events.up_to_now().await.is_empty());
        // It is still there for another try, and an answer in a thread can have one too.
        let mut input = of(&files[10..]);
        input["thread_id"] = sent["id"].clone();
        assert_eq!(ada.call("message.send", input).await["files"].as_array().unwrap().len(), 2);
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
        for (field, value) in
            [("thread_id", json!("x")), ("file_ids", json!("1")), ("text", json!(5)), ("nonce", json!(5))]
        {
            let mut input = json!({"channel": "general", "text": "Hello"});
            input[field] = value;
            let e = ada.fails("message.send", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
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

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session};
    use crate::server::{Client, TestServer};

    /// The ids of a page, and whether there are older and newer ones.
    async fn page(client: &Client, input: Value) -> (Vec<i64>, bool, bool) {
        let page = client.call("message.list", input.clone()).await;
        let ids: Vec<_> = page["items"].as_array().unwrap().iter().map(|m| m["id"].as_i64().unwrap()).collect();
        let (older, newer) = (page["has_older"] == true, page["has_newer"] == true);
        assert_eq!((&page["count"], page.get("truncated")), (&json!(ids.len()), None));
        assert_eq!(page["root"]["id"], input["thread_id"]);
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

    /// Only the replies, with their root apart. Everybody who can read the channel can read them.
    #[tokio::test]
    async fn a_thread() {
        let s = TestServer::start().await;
        let ada = nine(&s).await;
        let say = async |thread: i64| {
            let input = json!({"channel": "general", "text": "Hm", "thread_id": thread});
            ada.call("message.send", input).await["id"].as_i64().unwrap()
        };
        assert_eq!(page(&ada, json!({"channel": "general", "thread_id": 3})).await, (vec![], false, false));
        let ids = [say(3).await, say(5).await, say(3).await, say(3).await];
        assert_eq!(ids, [10, 11, 12, 13]);
        for (part, ids, older, newer) in [
            (json!({}), vec![10, 12, 13], false, false),
            (json!({"limit": 2}), vec![12, 13], true, false),
            (json!({"before": 12}), vec![10], false, true),
            (json!({"after": 10, "limit": 1}), vec![12], true, true),
            (json!({"around": 12, "limit": 2}), vec![12, 13], true, false),
            (json!({"around": 3}), vec![10, 12, 13], false, false),
        ] {
            let mut input = part;
            input["channel"] = json!("general");
            input["thread_id"] = json!(3);
            assert_eq!(page(&ada, input.clone()).await, (ids.clone(), older, newer), "{input}");
            assert_eq!(page(&s.owner(), input.clone()).await.0, ids);
        }
        let of_reply = ada.call("message.list", json!({"channel": "general", "thread_id": 12})).await;
        assert_eq!((&of_reply["root"]["id"], &of_reply["root"]["reply_count"]), (&json!(3), &json!(3)));
        assert_eq!(page(&ada, json!({"channel": "general", "after": 9})).await, (vec![], true, false));

        // Without its first message it goes on, until its last reply goes.
        for id in [3, 12, 13] {
            ada.call("message.delete", json!({"message_id": id})).await;
        }
        assert_eq!(page(&ada, json!({"channel": "general", "thread_id": 3})).await, (vec![10], false, false));
        assert_eq!(say(3).await, 14);
        assert_eq!(page(&ada, json!({"channel": "general"})).await.0, [1, 3, 5, 7, 9]);
        for id in [10, 14] {
            ada.call("message.delete", json!({"message_id": id})).await;
        }
        assert_eq!(ada.fails("message.list", json!({"channel": "general", "thread_id": 3})).await.status, 404);
        assert_eq!(page(&ada, json!({"channel": "general"})).await.0, [1, 5, 7, 9]);
    }

    /// Wherever a channel is asked, `@ben` is one. Only a message makes it when it is not there yet.
    #[tokio::test]
    async fn of_a_person() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let none = "This conversation doesn’t exist, or you’re not in it.";
        let mut his = ben.events().await;
        for id in ["message.list", "channel.show", "channel.mark_read", "channel.list_members", "typing.start"] {
            is(ada.fails(id, json!({"channel": "@ben"})).await, 404, none);
            is(ada.fails(id, json!({"channel": "@nobody"})).await, 404, "That person doesn’t exist.");
        }
        let search = json!({"query": "out", "channel": "@ben"});
        is(ada.fails("message.search", search.clone()).await, 404, none);
        assert!(his.up_to_now().await.is_empty(), "looking makes no conversation");

        let sent = ben.call("message.send", json!({"channel": "@ada", "text": "It is out."})).await;
        for channel in [json!("@ben"), sent["channel_id"].clone()] {
            let page = ada.call("message.list", json!({"channel": channel})).await;
            assert_eq!(page["items"], json!([sent]));
        }
        assert_eq!(ada.call("message.search", search).await["items"], json!([sent]));
        assert_eq!(ada.call("channel.mark_read", json!({"channel": "@ben"})).await["unread_count"], 0);
        ada.call("typing.start", json!({"channel": "@ben"})).await;
        ada.call("channel.set_notify", json!({"channel": "@ben", "notify": "none"})).await;
        is(ada.fails("channel.archive", json!({"channel": "@ben"})).await, 400, "This is a direct message.");
        // Hers with him is not Cara's with him.
        is(cara.fails("message.list", json!({"channel": "@ben"})).await, 404, none);
        // What one wrote with somebody who has gone can still be read.
        let (id, now) = (ben.id, s.clock().now());
        s.app.store.write(move |tx, _| moot_server::store::deactivate(tx, id, now)).await.unwrap();
        assert_eq!(ada.call("message.list", json!({"channel": "@ben"})).await["items"], json!([sent]));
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
            (json!({"limit": 0}), "limit is 1 or more.", Some("limit")),
        ] {
            let mut input = input;
            input["channel"] = json!("general");
            let e = ada.fails("message.list", input).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), field);
        }
        for (input, field) in [
            (json!({"thread_id": "x"}), "thread_id"),
            (json!({"before": "x"}), "before"),
            (json!({"limit": -1}), "limit"),
        ] {
            let mut input = input;
            input["channel"] = json!("general");
            let e = ada.fails("message.list", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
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
        for (input, field) in [
            (nothing(), "message_id"),
            (json!({"message_id": "1"}), "message_id"),
            (json!({"message_id": 1, "channel": "general"}), "channel"),
        ] {
            let e = ada.fails("message.show", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        for id in [0, -1, 999] {
            is(ada.fails("message.show", json!({"message_id": id})).await, 404, "That message is gone.");
        }
    }
}

mod edit {
    use std::time::Duration;

    use serde_json::json;

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let old = ada.call("message.send", json!({"channel": "general", "text": "the secrt plan"})).await;
        ada.call("message.send", json!({"channel": "general", "text": "Another"})).await;
        let (mut hers, mut his) = (ada.events().await, ben.events().await);
        s.clock().advance(Duration::from_secs(60));

        // The text is put right as that of a new one.
        let new = ada.call("message.edit", json!({"message_id": 1, "text": "\n  the **secret** plan\u{7} \n"})).await;
        let mut expected = old.clone();
        expected["text"] = json!("  the **secret** plan");
        expected["edited_at"] = json!(s.clock().now());
        assert_eq!(new, expected);
        assert_eq!(ben.call("message.show", json!({"message_id": 1})).await, new);
        assert_eq!(ben.call("message.list", json!({"channel": "general"})).await["items"][0], new);
        let heard = hers.up_to_now().await;
        assert_eq!(types(&heard), ["message.updated"]);
        assert_eq!(heard[0]["data"], json!({"message": new, "thread": null}));
        assert_eq!(his.up_to_now().await, heard);

        // The same again changes nothing.
        s.clock().advance(Duration::from_secs(60));
        let again = json!({"message_id": 1, "text": "  the **secret** plan "});
        assert_eq!(ada.call("message.edit", again).await, new);
        assert!(hers.up_to_now().await.is_empty());

        // Whoever comes back later hears of the message as it is now. The other one is as it was.
        let missed = ben.events_since(0).await.until(|e| e["type"] == "ping").await;
        let of = |id: i64| missed.iter().filter(move |e| e["data"]["message"]["id"] == id);
        assert_eq!(of(1).map(|e| &e["type"]).collect::<Vec<_>>(), ["message.created", "message.updated"]);
        assert!(of(1).all(|e| e["data"]["message"] == new));
        assert_eq!(of(2).next().unwrap()["data"]["message"]["text"], "Another");
        assert!(!json!(missed).to_string().contains("secrt"));

        // Sending it once more after a lost answer gives it as it is now.
        let sent = json!({"channel": "general", "text": "one", "nonce": "a"});
        ada.call("message.send", sent.clone()).await;
        ada.call("message.edit", json!({"message_id": 3, "text": "two"})).await;
        assert_eq!(ada.call("message.send", sent).await["text"], "two");
    }

    /// The files stay as they are, and with one the text may go.
    #[tokio::test]
    async fn with_a_file() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let id = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
        let sent = ada.call("message.send", json!({"channel": "general", "text": "Here", "file_ids": [id]})).await;
        for text in ["Here it is", ""] {
            let new = ada.call("message.edit", json!({"message_id": 1, "text": text})).await;
            assert_eq!((&new["text"], &new["files"]), (&json!(text), &sent["files"]));
        }
    }

    /// Who a message is for follows what it says now, and so do the counts.
    #[tokio::test]
    async fn names_somebody_else() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let counts = async || {
            let mut all = Vec::new();
            for client in [&ben, &cara] {
                let general = client.call("channel.show", json!({"channel": "general"})).await;
                all.push(general["me"]["mention_count"].as_u64().unwrap());
            }
            all
        };
        ada.call("message.send", json!({"channel": "general", "text": "@ben look"})).await;
        assert_eq!(counts().await, [1, 0]);
        let mut events = ben.events().await;
        for (text, who, now) in [
            ("@cara look", vec![cara.id], [0, 1]),
            ("@cara and @ben look", vec![ben.id, cara.id], [1, 1]),
            ("look", vec![], [0, 0]),
            ("@channel look", vec![s.owner().id, ben.id, cara.id], [1, 1]),
        ] {
            let new = ada.call("message.edit", json!({"message_id": 1, "text": text})).await;
            assert_eq!((&new["named_user_ids"], &new["for_user_ids"]), (&json!(who), &json!(who)), "{text}");
            assert_eq!(events.next("message.updated").await["data"]["message"], new);
            assert_eq!(counts().await, now, "{text}");
        }
        ada.call("message.delete", json!({"message_id": 1})).await;
        let gone = &events.next("message.deleted").await["data"]["message"];
        assert_eq!((&gone["named_user_ids"], &gone["for_user_ids"]), (&json!([]), &json!([])));
        assert_eq!(counts().await, [0, 0]);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM mentions").await, json!([0]));
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("message.edit", json!({"message_id": 1, "text": "Hello"})).await;

        let s = TestServer::start().await;
        let (ada, ben, olga) = (s.member("ada").await, s.member("ben").await, s.owner());
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("message.send", json!({"channel": "plans", "text": "Hello"})).await;
        let mut events = ada.events().await;
        let input = json!({"message_id": 1, "text": "Bye"});
        for client in [&ben, &olga] {
            let e = client.fails("message.edit", input.clone()).await;
            assert_eq!(e.code, "forbidden");
            is(e, 403, "Only the person who wrote it can do this.");
        }
        // Who has left cannot change what they said there.
        ada.call("channel.leave", json!({"channel": "plans"})).await;
        is(ada.fails("message.edit", input.clone()).await, 403, "Join #plans first.");
        ada.call("channel.join", json!({"channel": "plans"})).await;
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        let e = ada.fails("message.edit", input.clone()).await;
        assert_eq!(e.code, "conflict");
        is(e, 409, "#plans is archived.");
        assert!(!types(&events.up_to_now().await).contains(&"message.updated"));

        // One in a private channel is as gone as one that never was.
        let secret = s.private("secret", &[ben.id]).await;
        let sent = ben.call("message.send", json!({"channel": secret, "text": "Hello"})).await;
        for client in [&ada, &olga] {
            let hidden = client.fails("message.edit", json!({"message_id": sent["id"], "text": "Bye"})).await;
            is(hidden, 404, "That message is gone.");
        }
        assert_eq!(ben.call("message.show", json!({"message_id": sent["id"]})).await, sent);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let sent = ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        let mut events = ada.events().await;
        for (text, message) in [
            ("", "Delete the message instead."),
            (" \r\n\t\u{0} ", "Delete the message instead."),
            (&"é".repeat(8001), "Use at most 8000 characters."),
        ] {
            let e = ada.fails("message.edit", json!({"message_id": 1, "text": text})).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), Some("text"));
        }
        for (input, field) in [
            (nothing(), "message_id"),
            (json!({"message_id": 1}), "text"),
            (json!({"text": "Hello"}), "message_id"),
            (json!({"message_id": 1, "text": null}), "text"),
            (json!({"message_id": 1, "text": "Hello", "file_ids": []}), "file_ids"),
        ] {
            let e = ada.fails("message.edit", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        for id in [0, -1, 999] {
            let e = ada.fails("message.edit", json!({"message_id": id, "text": "Bye"})).await;
            is(e, 404, "That message is gone.");
        }
        assert_eq!(ada.call("message.show", json!({"message_id": 1})).await, sent);
        ada.call("message.delete", json!({"message_id": 1})).await;
        is(ada.fails("message.edit", json!({"message_id": 1, "text": "Bye"})).await, 404, "That message is gone.");
        assert_eq!(types(&events.up_to_now().await), ["message.deleted"]);
    }
}

mod delete {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let sent = ada.call("message.send", json!({"channel": "general", "text": "the first secret"})).await;
        ada.call("message.edit", json!({"message_id": 1, "text": "the second secret"})).await;
        ada.call("message.send", json!({"channel": "general", "text": "Another"})).await;
        let (mut hers, mut his) = (ada.events().await, ben.events().await);
        s.clock().advance(Duration::from_secs(60));

        assert_eq!(ada.call("message.delete", json!({"message_id": 1})).await, nothing());
        let heard = hers.up_to_now().await;
        assert_eq!(types(&heard), ["message.deleted"]);
        let left = &heard[0]["data"]["message"];
        assert_eq!((&left["id"], &left["user_id"], &left["text"]), (&json!(1), &sent["user_id"], &json!("")));
        assert_eq!((&left["deleted_at"], &heard[0]["data"]["thread"]), (&json!(s.clock().now()), &json!(null)));
        assert_eq!(his.up_to_now().await, heard);

        is(ben.fails("message.show", json!({"message_id": 1})).await, 404, "That message is gone.");
        is(ada.fails("message.delete", json!({"message_id": 1})).await, 404, "That message is gone.");
        let list = ben.call("message.list", json!({"channel": "general"})).await;
        assert_eq!((&list["count"], &list["items"][0]["text"]), (&json!(1), &json!("Another")));
        let general = ben.call("channel.show", json!({"channel": "general"})).await;
        assert_eq!(general["me"]["unread_count"], 1);

        // Its text is nowhere: not in what one missed, and not in the database.
        let missed = ben.events_since(0).await.until(|e| e["type"] == "ping").await;
        let of: Vec<_> = missed.iter().filter(|e| e["data"]["message"]["id"] == 1).collect();
        assert_eq!(
            of.iter().map(|e| &e["type"]).collect::<Vec<_>>(),
            ["message.created", "message.updated", "message.deleted"]
        );
        assert!(of.iter().all(|e| &e["data"]["message"] == left));
        let left = s.ask("SELECT json_array(count(*)) FROM events WHERE payload LIKE '%secret%'").await;
        assert_eq!(left, json!([0]));
        assert_eq!(s.ask("SELECT json_array(text) FROM messages WHERE id = 1").await, json!([""]));

        // An admin deletes that of somebody else, also in an archived channel, and without being in it.
        ada.call("channel.create", json!({"name": "plans"})).await;
        for text in ["one", "two"] {
            ada.call("message.send", json!({"channel": "plans", "text": text})).await;
        }
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        s.admin("cleo").await.call("message.delete", json!({"message_id": 3})).await;
        ada.call("message.delete", json!({"message_id": 4})).await;
        assert_eq!(ada.call("message.list", json!({"channel": "plans"})).await["count"], 0);
    }

    /// contract.md, section 6, "Deleting a message".
    #[tokio::test]
    async fn a_thread_counts_what_is_left() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        for (i, client) in [&ada, &ada, &ben, &ada].into_iter().enumerate() {
            s.clock().advance(Duration::from_secs(1));
            let thread = (i > 0).then_some(1);
            client.call("message.send", json!({"channel": "general", "text": "Hello", "thread_id": thread})).await;
        }
        let mut events = ben.events().await;
        let time = async |id: i64| ben.call("message.show", json!({"message_id": id})).await["created_at"].clone();
        let (second, third) = (time(2).await, time(3).await);
        let deleted = async |id: i64| ada.call("message.delete", json!({"message_id": id})).await;

        deleted(4).await;
        let thread = |count: u32, last: &Value, users: Value| json!({"id": 1, "reply_count": count, "last_reply_at": last, "reply_user_ids": users});
        assert_eq!(events.next("message.deleted").await["data"]["thread"], thread(2, &third, json!([ben.id, ada.id])));
        // The first message goes. Its place stays as long as there are replies, and there is nothing more to do with it.
        deleted(1).await;
        let root = ben.call("message.show", json!({"message_id": 1})).await;
        assert_eq!((&root["text"], &root["reply_count"]), (&json!(""), &json!(2)));
        is(ada.fails("message.delete", json!({"message_id": 1})).await, 404, "That message is gone.");
        is(ada.fails("message.edit", json!({"message_id": 1, "text": "x"})).await, 404, "That message is gone.");
        events.next("message.deleted").await;
        ben.call("message.edit", json!({"message_id": 3, "text": "Changed"})).await;
        let updated = events.next("message.updated").await;
        assert_eq!(updated["data"]["thread"], thread(2, &third, json!([ben.id, ada.id])));
        ben.call("message.delete", json!({"message_id": 3})).await;
        assert_eq!(events.next("message.deleted").await["data"]["thread"], thread(1, &second, json!([ada.id])));
        deleted(2).await;
        assert_eq!(events.next("message.deleted").await["data"]["thread"], thread(0, &json!(null), json!([])));
        is(ben.fails("message.show", json!({"message_id": 1})).await, 404, "That message is gone.");
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("message.delete", json!({"message_id": 1})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let sent = ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        let mut events = ada.events().await;
        for client in [&ben, &s.bot("bot").await] {
            let e = client.fails("message.delete", json!({"message_id": 1})).await;
            assert_eq!(e.code, "forbidden");
            is(e, 403, "Only an admin can do this, or the person who wrote it.");
        }
        assert_eq!(ben.call("message.show", json!({"message_id": 1})).await, sent);
        assert!(events.up_to_now().await.is_empty());

        // An admin who is not in a private channel learns nothing of what is in it. Nor does who wrote it and has left.
        let secret = s.private("secret", &[ada.id, ben.id]).await;
        let sent = ben.call("message.send", json!({"channel": secret, "text": "Hello"})).await;
        ben.call("channel.leave", json!({"channel": secret})).await;
        for client in [&ben, &s.owner(), &s.admin("cleo").await] {
            is(client.fails("message.delete", json!({"message_id": sent["id"]})).await, 404, "That message is gone.");
        }
        assert_eq!(ada.call("message.show", json!({"message_id": sent["id"]})).await, sent);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (input, field) in [
            (nothing(), "message_id"),
            (json!({"message_id": "1"}), "message_id"),
            (json!({"message_id": 1, "text": "Hello"}), "text"),
        ] {
            let e = ada.fails("message.delete", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        for id in [0, -1, 999] {
            is(ada.fails("message.delete", json!({"message_id": id})).await, 404, "That message is gone.");
        }
    }
}

mod react {
    use std::time::Duration;

    use serde_json::json;

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        let mut expected = ada.call("message.send", json!({"channel": "plans", "text": "The rack is in"})).await;
        let (mut his, mut others) = (ben.events().await, s.owner().events().await);

        // All in one moment, and still in the order in which they came.
        let react = async |by: &crate::server::Client, emoji: &str| {
            by.call("message.react", json!({"message_id": 1, "emoji": emoji})).await
        };
        react(&ben, "🎉").await;
        react(&ada, "👀").await;
        react(&ben, "👀").await;
        let now = react(&ada, "🎉").await;
        expected["reactions"] = json!([
            {"emoji": "🎉", "user_ids": [ben.id, ada.id]},
            {"emoji": "👀", "user_ids": [ada.id, ben.id]},
        ]);
        assert_eq!(now, expected);
        assert_eq!(ben.call("message.show", json!({"message_id": 1})).await, expected);
        assert_eq!(ben.call("message.list", json!({"channel": "plans"})).await["items"][0], expected);

        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["reaction.added"; 4]);
        let first = json!({"channel_id": expected["channel_id"], "message_id": 1, "emoji": "🎉", "user_id": ben.id});
        assert_eq!(heard[0]["data"], first);
        // It is for nobody, and who only looks at the channel hears nothing.
        assert!(others.up_to_now().await.is_empty());
        let me = &ben.call("channel.show", json!({"channel": "plans"})).await["me"];
        assert_eq!((&me["unread_count"], &me["mention_count"]), (&json!(1), &json!(0)));

        // An edit leaves them, and deleting takes them away.
        s.clock().advance(Duration::from_secs(60));
        let edited = ada.call("message.edit", json!({"message_id": 1, "text": "It is in"})).await;
        assert_eq!(edited["reactions"], expected["reactions"]);
        his.up_to_now().await;
        ada.call("message.delete", json!({"message_id": 1})).await;
        assert_eq!(his.next("message.deleted").await["data"]["message"]["reactions"], json!([]));
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM reactions").await, json!([0]));
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        let input = json!({"message_id": 1, "emoji": "🎉"});
        let once = ada.call("message.react", input.clone()).await;
        let mut events = ada.events().await;
        assert_eq!(ada.call("message.react", input).await, once);
        assert!(events.up_to_now().await.is_empty());
    }

    /// The 21st is refused, and one that is there can still be joined.
    #[tokio::test]
    async fn twenty_are_the_most() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        let animals: Vec<_> = ('🐀'..).take(21).map(|c| json!({"message_id": 1, "emoji": c})).collect();
        for input in &animals[..20] {
            ada.call("message.react", input.clone()).await;
        }
        let e = ben.fails("message.react", animals[20].clone()).await;
        assert_eq!(e.code, "conflict");
        is(e, 409, "A message can have 20 different emoji.");
        ada.call("message.react", animals[0].clone()).await;
        let full = ben.call("message.react", animals[0].clone()).await;
        assert_eq!(full["reactions"].as_array().unwrap().len(), 20);
        assert_eq!(full["reactions"][0]["user_ids"], json!([ada.id, ben.id]));
        // With one gone there is room again.
        ada.call("message.unreact", animals[1].clone()).await;
        ben.call("message.react", animals[20].clone()).await;
    }

    #[tokio::test]
    async fn refused() {
        refuses("message.react").await;
    }

    /// Who may not call it: the same for both.
    pub async fn refuses(op: &str) {
        let input = json!({"message_id": 1, "emoji": "🎉"});
        refused_without_a_session(op, input.clone()).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("message.send", json!({"channel": "plans", "text": "Hello"})).await;
        let before = ada.call("message.react", input.clone()).await;
        let mut events = ada.events().await;
        is(ben.fails(op, input.clone()).await, 403, "Join #plans first.");
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        is(ada.fails(op, input).await, 409, "#plans is archived.");
        assert_eq!(types(&events.up_to_now().await), ["channel.archived"]);
        assert_eq!(ada.call("message.show", json!({"message_id": 1})).await, before);

        // One in a private channel is as gone as one that never was.
        let secret = s.private("secret", &[ben.id]).await;
        let sent = ben.call("message.send", json!({"channel": secret, "text": "Hello"})).await;
        for client in [&ada, &s.owner()] {
            let hidden = client.fails(op, json!({"message_id": sent["id"], "emoji": "🎉"})).await;
            is(hidden, 404, "That message is gone.");
        }
    }

    #[tokio::test]
    async fn bad_input() {
        takes_one_emoji("message.react").await;
    }

    /// What they do not take, the same for both.
    pub async fn takes_one_emoji(op: &str) {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        let mut events = ada.events().await;
        for emoji in ["", "ok", "🎉 🎉", "🎉\n", "🎉\u{0}", &"🎉".repeat(9)] {
            let e = ada.fails(op, json!({"message_id": 1, "emoji": emoji})).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", "Use one emoji."));
            assert_eq!(e.field.as_deref(), Some("emoji"));
        }
        for (input, field) in [
            (nothing(), "message_id"),
            (json!({"message_id": 1}), "emoji"),
            (json!({"emoji": "🎉"}), "message_id"),
            (json!({"message_id": 1, "emoji": null}), "emoji"),
            (json!({"message_id": 1, "emoji": "🎉", "user_id": 1}), "user_id"),
        ] {
            let e = ada.fails(op, input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        for id in [0, -1, 999] {
            is(ada.fails(op, json!({"message_id": id, "emoji": "🎉"})).await, 404, "That message is gone.");
        }
        assert!(events.up_to_now().await.is_empty());
        // At the limit: 32 bytes.
        ada.call(op, json!({"message_id": 1, "emoji": "🎉".repeat(8)})).await;
        ada.call("message.delete", json!({"message_id": 1})).await;
        is(ada.fails(op, json!({"message_id": 1, "emoji": "🎉"})).await, 404, "That message is gone.");
    }
}

mod unreact {
    use serde_json::json;

    use super::react::{refuses, takes_one_emoji};
    use crate::ops::types;
    use crate::server::TestServer;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        for (by, emoji) in [(&ada, "🎉"), (&ben, "👀"), (&ben, "🎉")] {
            by.call("message.react", json!({"message_id": 1, "emoji": emoji})).await;
        }
        let mut hers = ada.events().await;

        // Only one's own goes, and an emoji that nobody has left goes with it.
        let left = ben.call("message.unreact", json!({"message_id": 1, "emoji": "🎉"})).await;
        let expected = json!([{"emoji": "🎉", "user_ids": [ada.id]}, {"emoji": "👀", "user_ids": [ben.id]}]);
        assert_eq!(left["reactions"], expected);
        let left = ben.call("message.unreact", json!({"message_id": 1, "emoji": "👀"})).await;
        assert_eq!(left["reactions"], json!([{"emoji": "🎉", "user_ids": [ada.id]}]));
        assert_eq!(ada.call("message.show", json!({"message_id": 1})).await, left);

        let heard = hers.up_to_now().await;
        assert_eq!(types(&heard), ["reaction.removed"; 2]);
        assert_eq!(heard[0]["data"], json!({"channel_id": 1, "message_id": 1, "emoji": "🎉", "user_id": ben.id}));
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        let input = json!({"message_id": 1, "emoji": "🎉"});
        ada.call("message.react", input.clone()).await;
        let mut events = ada.events().await;
        // That of somebody else stays.
        assert_eq!(ben.call("message.unreact", input.clone()).await["reactions"][0]["user_ids"], json!([ada.id]));
        ada.call("message.unreact", input.clone()).await;
        assert_eq!(ada.call("message.unreact", input).await["reactions"], json!([]));
        assert_eq!(types(&events.up_to_now().await), ["reaction.removed"]);
    }

    #[tokio::test]
    async fn refused() {
        refuses("message.unreact").await;
    }

    #[tokio::test]
    async fn bad_input() {
        takes_one_emoji("message.unreact").await;
    }
}

/// Finding messages by their words.
mod search {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::ops::{hidden_from_outsiders, is, refused_without_a_session};
    use crate::server::{Client, TestServer, nothing};

    /// The texts that a search finds, in their order.
    async fn found(by: &Client, input: Value) -> Vec<String> {
        let list = by.call("message.search", input).await;
        list["items"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().into()).collect()
    }

    async fn words(by: &Client, query: &str) -> Vec<String> {
        found(by, json!({"query": query})).await
    }

    async fn say(by: &Client, channel: impl Into<Value>, text: &str) -> i64 {
        let sent = by.call("message.send", json!({"channel": channel.into(), "text": text})).await;
        sent["id"].as_i64().unwrap()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut events = ben.events().await;
        say(&ada, "general", "The frame is here").await;
        let last = say(&ada, "general", "Two FRAMES more, on Friday").await;
        events.up_to_now().await;

        // The newest first, and each as `message.show` gives it.
        let list = ben.call("message.search", json!({"query": "frame"})).await;
        let shown = ben.call("message.show", json!({"message_id": last})).await;
        assert_eq!(list["items"][0], shown);
        let rest = json!([list["count"], list["limit"], list["truncated"], list["next_cursor"]]);
        assert_eq!(rest, json!([2, 20, false, null]));
        assert!(events.up_to_now().await.is_empty(), "nobody hears of a search");
        assert_eq!(words(&s.bot("bot").await, "frame").await.len(), 2);
    }

    /// contract.md, section 6, "Search queries".
    #[tokio::test]
    async fn words_and_phrases() {
        search_cases(TestServer::start().await).await;
    }

    #[tokio::test]
    #[ignore = "needs scripts/test-postgres.sh"]
    async fn words_and_phrases_on_postgres() {
        search_cases(TestServer::with(crate::server::Options { postgres: true, ..Default::default() }).await).await;
    }

    async fn search_cases(s: TestServer) {
        let ada = s.member("ada").await;
        let texts = [
            "The deployment is on Friday",
            "Friday: deploy the rack, or not",
            "Un café près de l’École",
            "NOT a star * and NEAR(the, van)",
            "Straße 12, 會議在星期五",
            "O'Brien sent a foo-bar",
        ];
        for text in texts {
            say(&ada, "general", text).await;
        }
        for (query, finds) in [
            // A word is also the start of a longer one, and never the middle.
            ("deploy", &[1, 0][..]),
            ("deployment", &[0]),
            ("ployment", &[]),
            // Every word, in any order.
            ("friday deploy", &[1, 0]),
            ("friday café", &[]),
            // A phrase: whole words in a row.
            ("\"on friday\"", &[0]),
            ("“on friday”", &[0]),
            ("\"friday on\"", &[]),
            ("\"on fri\"", &[]),
            ("deploy \"the rack\"", &[1]),
            // A lone quote is dropped.
            ("\"friday", &[1, 0]),
            // Neither case nor accents matter, whoever wrote them.
            ("CAFE ecole", &[2]),
            ("fríday", &[1, 0]),
            // What is an operator elsewhere is a word here.
            ("deploy OR café", &[]),
            ("deploy NOT rack", &[1]),
            ("NOT", &[3, 1]),
            ("NEAR(the van)", &[3]),
            ("near(", &[3]),
            ("star *", &[3]),
            ("dep*", &[1, 0]),
            ("text:friday", &[]),
            ("^friday", &[1, 0]),
            ("-friday", &[1, 0]),
            ("o'brien", &[5]),
            ("foo-bar", &[5]),
            ("strasse", &[]),
            ("會議", &[4]),
            ("deploy\0ment", &[0]),
            // The first ten count.
            ("the the the the the the the the the the nothing", &[3, 1, 0]),
        ] {
            let finds: Vec<_> = finds.iter().map(|i: &usize| texts[*i]).collect();
            assert_eq!(words(&ada, query).await, finds, "{query}");
        }
    }

    #[tokio::test]
    async fn channel_author_and_dates() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let begin = s.clock().now().0;
        say(&ada, "general", "frame 1").await;
        s.clock().advance(Duration::from_secs(60));
        say(&ada, "plans", "frame 2").await;
        s.clock().advance(Duration::from_secs(60));
        say(&ben, "general", "frame 3").await;
        for (rest, finds) in [
            (json!({}), &["frame 3", "frame 2", "frame 1"][..]),
            (json!({"channel": "#plans"}), &["frame 2"]),
            (json!({"channel": s.general}), &["frame 3", "frame 1"]),
            (json!({"author": "@ada"}), &["frame 2", "frame 1"]),
            (json!({"author": ben.id}), &["frame 3"]),
            (json!({"author": "ada", "channel": "general"}), &["frame 1"]),
            // The start is in it, the end is not.
            (json!({"from": begin + 60_000}), &["frame 3", "frame 2"]),
            (json!({"to": begin + 60_000}), &["frame 1"]),
            (json!({"from": begin + 60_000, "to": begin + 60_001}), &["frame 2"]),
            (json!({"from": begin + 1, "to": begin}), &[]),
            // As one says it, with the clock of the server.
            (json!({"from": "0d"}), &["frame 3"]),
            (json!({"from": "1h", "to": "0h"}), &["frame 2", "frame 1"]),
            (json!({"from": " 3d "}), &["frame 3", "frame 2", "frame 1"]),
            (json!({"to": "3d"}), &[]),
            (json!({"from": "2020-02-29"}), &["frame 3", "frame 2", "frame 1"]),
            (json!({"from": (begin + 60_000).to_string()}), &["frame 3", "frame 2"]),
        ] {
            let mut input = rest;
            input["query"] = json!("frame");
            assert_eq!(found(&ada, input.clone()).await, finds, "{input}");
        }
    }

    /// The page after another one goes on where it ended, whatever was written since.
    #[tokio::test]
    async fn in_pages() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for i in 0..5 {
            say(&ada, "general", &format!("frame {i}")).await;
        }
        let first = ada.call("message.search", json!({"query": "frame", "limit": 2})).await;
        assert_eq!((&first["count"], &first["truncated"]), (&json!(2), &json!(true)));
        say(&ada, "general", "frame 5").await;
        let mut texts = Vec::new();
        let mut cursor = first["next_cursor"].clone();
        while !cursor.is_null() {
            let page = ada.call("message.search", json!({"query": "frame", "limit": 2, "cursor": cursor})).await;
            texts.extend(page["items"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().to_string()));
            cursor = page["next_cursor"].clone();
        }
        assert_eq!(texts, ["frame 2", "frame 1", "frame 0"]);
    }

    /// What can be read is found, and nothing else.
    #[tokio::test]
    async fn only_what_one_can_read() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        // He is not in it, and it is archived. It is public, and that is enough.
        ada.call("channel.create", json!({"name": "old"})).await;
        say(&ada, "old", "frame in old").await;
        ada.call("channel.archive", json!({"channel": "old"})).await;
        let root = say(&ada, "general", "Which one?").await;
        ada.call("message.send", json!({"channel": "general", "text": "frame in a reply", "thread_id": root})).await;
        let secret = s.private("secret", &[ada.id]).await;
        say(&ada, secret, "frame in secret").await;
        let dm = ada.call("dm.open", json!({"users": ["olga"]})).await["id"].clone();
        say(&ada, dm, "frame between us").await;

        let open = ["frame in a reply", "frame in old"];
        assert_eq!(words(&ada, "frame").await, ["frame between us", "frame in secret", open[0], open[1]]);
        assert_eq!(words(&s.owner(), "frame").await, ["frame between us", open[0], open[1]]);
        for client in [&ben, &s.admin("cleo").await, &s.bot("bot").await] {
            assert_eq!(words(client, "frame").await, open);
            let mine = json!({"query": "frame", "author": "ada", "limit": 1});
            let list = client.call("message.search", mine).await;
            // Nor does a page say that there was more.
            let next = json!({"query": "frame", "author": "ada", "limit": 1, "cursor": list["next_cursor"]});
            let last = client.call("message.search", next).await;
            assert_eq!((&last["items"][0]["text"], &last["truncated"]), (&json!(open[1]), &json!(false)));
        }
        // Who comes in finds it, who leaves does not.
        ada.call("channel.add_member", json!({"channel": secret, "user": "ben"})).await;
        assert_eq!(words(&ben, "secret").await, ["frame in secret"]);
        ben.call("channel.leave", json!({"channel": secret})).await;
        assert!(words(&ben, "secret").await.is_empty());
    }

    #[tokio::test]
    async fn an_edit_and_a_delete_are_followed() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let id = say(&ada, "general", "The frame is here").await;
        ada.call("message.edit", json!({"message_id": id, "text": "The wheel is here"})).await;
        assert!(words(&ada, "frame").await.is_empty());
        assert_eq!(words(&ada, "wheel").await, ["The wheel is here"]);
        // A deleted one with replies still shows in its channel. Here it does not.
        let reply = json!({"channel": "general", "text": "Which wheel?", "thread_id": id});
        ada.call("message.send", reply).await;
        ada.call("message.delete", json!({"message_id": id})).await;
        assert_eq!(words(&ada, "wheel").await, ["Which wheel?"]);
        assert!(words(&ada, "here").await.is_empty());
        // The index says the same as the table.
        s.app
            .store
            .write(|tx, _| {
                match tx {
                    moot_server::store::Transaction::Sqlite(_) => {
                        tx.execute("INSERT INTO messages_fts (messages_fts, rank) VALUES ('integrity-check', 1)", [])?;
                    }
                    moot_server::store::Transaction::Postgres(_) => {
                        let wrong = "SELECT 1 FROM messages WHERE search_text <> ' ' || moot_words(text) || ' '";
                        assert!(!tx.prepare(wrong)?.exists([])?);
                    }
                }
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("message.search", json!({"query": "hello"})).await;
        hidden_from_outsiders("message.search", json!({"query": "hello"})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for query in ["", " ", "\"", "*", "()", "🎉", "\0"] {
            let e = ada.fails("message.search", json!({"query": query})).await;
            assert_eq!((e.status, e.field.as_deref()), (400, Some("query")), "{query}");
            assert_eq!(e.message, "Search for at least one letter or number.");
        }
        // Characters, not bytes.
        ada.call("message.search", json!({"query": "é".repeat(200)})).await;
        let e = ada.fails("message.search", json!({"query": "é".repeat(201)})).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("query")));
        assert_eq!(e.message, "Use at most 200 characters.");

        for (limit, used) in [(1, 1), (100, 100), (101, 100), (u32::MAX, 100)] {
            assert_eq!(ada.call("message.search", json!({"query": "a", "limit": limit})).await["limit"], used);
        }
        for (key, value, field) in [
            ("limit", json!(0), Some("limit")),
            ("cursor", json!("x"), Some("cursor")),
            ("cursor", json!("0"), Some("cursor")),
            ("limit", json!(-1), Some("limit")),
            ("query", json!(1), Some("query")),
            ("sort", json!("oldest"), Some("sort")),
            ("from", json!("yesterday"), Some("from")),
            ("from", json!(""), Some("from")),
            ("to", json!("2026-02-30"), Some("to")),
            ("to", json!(1.5), Some("to")),
        ] {
            let mut input = json!({"query": "a"});
            input[key] = value;
            let e = ada.fails("message.search", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", field), "{input}");
        }
        let e = ada.fails("message.search", json!({"query": "a", "from": "soon"})).await;
        assert_eq!(e.message, "Write a date (2026-03-12), or how long ago (3d, 12h).");
        assert_eq!(ada.fails("message.search", nothing()).await.status, 400);
        let nobody = ada.fails("message.search", json!({"query": "a", "author": "nobody"})).await;
        is(nobody, 404, "That person doesn’t exist.");
    }
}
