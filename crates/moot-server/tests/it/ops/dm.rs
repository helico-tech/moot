mod open {
    use serde_json::{Value, json};

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let bot = s.bot("bot").await;
        let (mut hers, mut his, mut other) = (ada.events().await, ben.events().await, s.owner().events().await);

        let dm = ada.call("dm.open", json!({"users": ["@ben"]})).await;
        let me = json!({
            "channel_id": 2, "last_read_id": 0, "notify": "default", "unread_count": 0, "mention_count": 0,
            "unread_thread_ids": [], "counted_to": 0,
        });
        let mut expected = json!({
            "id": 2, "kind": "dm", "name": null, "topic": "", "created_by": ada.id, "created_at": s.clock().now(),
            "archived_at": null, "member_count": 2, "member_ids": [ada.id, ben.id], "last_message_id": null,
            "last_message_at": null, "me": me,
        });
        assert_eq!(dm, expected);
        expected.as_object_mut().unwrap().remove("me");
        for events in [&mut hers, &mut his] {
            let heard = events.up_to_now().await;
            assert_eq!(types(&heard), ["channel.created", "read.updated"]);
            assert_eq!(heard[0]["data"], json!({"channel": expected}));
            assert_eq!(heard[1]["data"], json!({"membership": me}));
        }

        // Every message in it is for the other one, also after an edit, and by the first reason that fits.
        let say = async |text: &str| ada.call("message.send", json!({"channel": 2, "text": text})).await;
        for (text, named) in [("Lunch?", vec![]), ("@ben, @cara and @channel", vec![ben.id])] {
            let sent = say(text).await;
            assert_eq!((&sent["named_user_ids"], &sent["for_user_ids"]), (&json!(named), &json!([ben.id])), "{text}");
        }
        let edited = ada.call("message.edit", json!({"message_id": 1, "text": "Lunch at one?"})).await;
        assert_eq!((&edited["named_user_ids"], &edited["for_user_ids"]), (&json!([]), &json!([ben.id])));
        let reasons = "SELECT json_group_array(reason) FROM mentions";
        assert_eq!(s.ask(reasons).await, json!(["dm", "user"]));
        let boot = ben.call("client.boot", nothing()).await;
        let place = &boot["channels"][1]["me"];
        assert_eq!((&place["unread_count"], &place["mention_count"]), (&json!(2), &json!(2)));
        ada.call("message.delete", json!({"message_id": 1})).await;
        assert_eq!(ben.call("channel.show", json!({"channel": 2})).await["me"]["mention_count"], 1);

        // Other people, another one. A bot can be in it, and open one too.
        let three = ada.call("dm.open", json!({"users": ["cara", ben.id]})).await;
        assert_eq!((&three["id"], &three["member_ids"]), (&json!(3), &json!([ada.id, ben.id, cara.id])));
        let sent = ada.call("message.send", json!({"channel": 3, "text": "All of us"})).await;
        assert_eq!(sent["for_user_ids"], json!([ben.id, cara.id]));
        let with_bot = bot.call("dm.open", json!({"users": ["ada"]})).await;
        assert_eq!(with_bot["member_ids"], json!([ada.id, bot.id]));
        assert!(other.up_to_now().await.is_empty());
    }

    /// A reply is for everyone in it too, and not only for who is in the thread.
    #[tokio::test]
    async fn a_thread_in_it() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        ada.call("dm.open", json!({"users": ["ben", "cara"]})).await;
        ada.call("message.send", json!({"channel": 2, "text": "Lunch?"})).await;
        cara.call("channel.mark_read", json!({"channel": 2})).await;
        let reply = ben.call("message.send", json!({"channel": 2, "text": "@ada yes", "thread_id": 1})).await;
        assert_eq!((&reply["named_user_ids"], &reply["for_user_ids"]), (&json!([ada.id]), &json!([ada.id, cara.id])));
        let reasons = "SELECT json_group_object(user_id, reason) FROM mentions WHERE message_id = 2";
        assert_eq!(s.ask(reasons).await, json!({(ada.id.to_string()): "user", (cara.id.to_string()): "dm"}));
        let me = cara.call("channel.show", json!({"channel": 2})).await["me"].clone();
        let new = (&me["unread_count"], &me["mention_count"], &me["unread_thread_ids"]);
        assert_eq!(new, (&json!(0), &json!(1), &json!([1])));
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let first = ada.call("dm.open", json!({"users": ["ben"]})).await;
        let mut events = ben.events().await;
        // The same people, whoever asks and however they say it.
        for (client, users) in [
            (&ada, json!(["ben"])),
            (&ada, json!(["@Ben", ben.id, "ada", "ben"])),
            (&ben, json!(["ada"])),
            (&ben, json!([ada.id, ben.id])),
        ] {
            assert_eq!(client.call("dm.open", json!({"users": users})).await, first);
        }
        // Notes to self are one too.
        let mine = ada.call("dm.open", json!({"users": ["ada"]})).await;
        assert_eq!(mine["member_ids"], json!([ada.id]));
        assert_eq!(ada.call("dm.open", json!({"users": [ada.id, "ada"]})).await, mine);
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn many_at_once_get_the_same() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut events = ben.events().await;
        let opens = (0..20).map(|i| {
            let (client, other) = if i % 2 == 0 { (ada.clone(), ben.id) } else { (ben.clone(), ada.id) };
            tokio::spawn(async move { client.call("dm.open", json!({"users": [other]})).await["id"].clone() })
        });
        for open in opens.collect::<Vec<_>>() {
            assert_eq!(open.await.unwrap(), 2);
        }
        assert_eq!(types(&events.up_to_now().await), ["channel.created", "read.updated"]);
    }

    /// Somebody who is deactivated cannot be written to anew. What there is stays, and reaches the others only.
    #[tokio::test]
    async fn with_somebody_who_has_gone() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let dm = ada.call("dm.open", json!({"users": ["ben"]})).await;
        let (id, now) = (ben.id, s.clock().now());
        s.app.store.write(move |tx, _| moot_server::store::deactivate(tx, id, now)).await.unwrap();

        let again = ada.call("dm.open", json!({"users": ["ben"]})).await;
        assert_eq!(
            (&again["id"], &again["member_ids"], &again["member_count"]),
            (&dm["id"], &dm["member_ids"], &json!(1))
        );
        let sent = ada.call("message.send", json!({"channel": dm["id"], "text": "Bye"})).await;
        assert_eq!(sent["for_user_ids"], json!([]));

        let e = ada.fails("dm.open", json!({"users": ["ben", "olga"]})).await;
        assert_eq!(e.code, "conflict");
        is(e, 409, "ben is deactivated.");
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("dm.open", json!({"users": ["olga"]})).await;

        // The people in it never change, and it is no channel to rename or to close.
        let s = TestServer::start().await;
        let (ada, _, _) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        ada.call("dm.open", json!({"users": ["ben"]})).await;
        let mut events = ada.events().await;
        for (op, more) in [
            ("channel.update", json!({"name": "ours"})),
            ("channel.archive", nothing()),
            ("channel.leave", nothing()),
            ("channel.add_member", json!({"user": "cara"})),
            ("channel.remove_member", json!({"user": "ben"})),
        ] {
            let mut input = more;
            input["channel"] = json!(2);
            is(ada.fails(op, input).await, 400, "This is a direct message.");
        }
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut ids = Vec::new();
        for i in 0..8 {
            ids.push(s.member(&format!("person-{i}")).await.id);
        }
        let mut events = ada.events().await;
        let none = ada.fails("dm.open", json!({"users": []})).await;
        assert_eq!((none.status, none.message.as_str()), (400, "Pick at least one person."));
        assert_eq!(none.field.as_deref(), Some("users"));
        // Nine with her, and nine names for one person.
        for users in [json!(ids), json!(vec![ids[0]; 9])] {
            let e = ada.fails("dm.open", json!({"users": users})).await;
            assert_eq!((e.status, e.message.as_str()), (400, "At most 8 people can be in it, you included."));
            assert_eq!(e.field.as_deref(), Some("users"));
        }
        for user in [json!(0), json!(999), json!("nobody"), json!("")] {
            is(ada.fails("dm.open", json!({"users": [ids[0], user]})).await, 404, "That person doesn’t exist.");
        }
        for input in [nothing(), json!({"users": "ada"}), json!({"users": [[1]]}), json!({"users": [1], "name": "x"})] {
            assert_eq!(ada.fails("dm.open", input).await.status, 400);
        }
        assert!(events.up_to_now().await.is_empty());

        ids[0] = ada.id;
        ids[7] = s.member("person-8").await.id;
        let most = ada.call("dm.open", json!({"users": ids})).await;
        assert_eq!(most["member_ids"].as_array().map(Vec::len), Some(8));
        // Sorted as numbers, not as text.
        let sorted: Vec<i64> = most["member_ids"].as_array().unwrap().iter().filter_map(Value::as_i64).collect();
        assert!(sorted.is_sorted() && sorted[7] >= 10, "{sorted:?}");
    }
}
