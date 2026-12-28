mod create {
    use serde_json::json;

    use crate::ops::{refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
        let (mut hers, mut his) = (ada.events().await, ben.events().await);

        let plans = ada.call("channel.create", json!({"name": " #Next  Plans", "topic": " What we\n build "})).await;
        let me = json!({
            "channel_id": 2, "last_read_id": 0, "notify": "default", "unread_count": 0, "mention_count": 0,
            "unread_thread_ids": [], "counted_to": 0,
        });
        let mut public = json!({
            "id": 2, "kind": "public", "name": "next-plans", "topic": "What we build", "created_by": ada.id,
            "created_at": s.clock().now(), "archived_at": null, "member_count": 1, "member_ids": null,
            "last_message_id": null, "last_message_at": null, "me": me,
        });
        assert_eq!(plans, public);
        assert_eq!(ada.call("client.boot", nothing()).await["channels"][1], plans);

        // Everyone hears that it is there. Only who is in it hears who joined, and only she of her own place.
        public.as_object_mut().unwrap().remove("me");
        let mut empty = public.clone();
        empty["member_count"] = json!(0);
        let data = |events: Vec<serde_json::Value>| -> Vec<_> { events.iter().map(|e| e["data"].clone()).collect() };
        let created = json!({"channel": empty});
        let joined = json!({"channel": public, "user_id": ada.id, "by_user_id": ada.id});
        let (heard, told) = (hers.up_to_now().await, his.up_to_now().await);
        assert_eq!(types(&heard), ["channel.created", "member.joined", "read.updated"]);
        assert_eq!(data(heard), [created.clone(), joined, json!({"membership": me})]);
        assert_eq!(types(&told), ["channel.created"]);
        assert_eq!(data(told), [created]);

        // One for the people in it. Nobody else hears of it.
        let money = bot.call("channel.create", json!({"name": "money", "kind": "private"})).await;
        assert_eq!(
            (&money["kind"], &money["topic"], &money["created_by"]),
            (&json!("private"), &json!(""), &json!(bot.id))
        );
        assert_eq!(bot.channel(json!("money")).await, money);
        assert!(his.up_to_now().await.is_empty() && hers.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.create", json!({"name": "plans"})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "old"})).await;
        ada.call("channel.archive", json!({"channel": "old"})).await;
        ada.call("channel.create", json!({"name": "money", "kind": "private"})).await;
        let mut events = ben.events().await;
        for (input, message, field) in [
            (json!({"name": " # "}), "Enter a name.", "name"),
            (json!({"name": "a/b"}), "Use letters, numbers, dashes and underscores.", "name"),
            (json!({"name": "é".repeat(81)}), "Use at most 80 characters.", "name"),
            (json!({"name": "42"}), "Use at least one letter.", "name"),
            (json!({"name": "plans", "topic": "é".repeat(301)}), "Use at most 300 characters.", "topic"),
        ] {
            let e = ben.fails("channel.create", input).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), Some(field));
        }
        for (input, field) in [
            (nothing(), "name"),
            (json!({"name": "plans", "kind": "dm"}), "kind"),
            (json!({"name": "plans", "members": [1]}), "members"),
        ] {
            let e = ben.fails("channel.create", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        // Of an archived one, and of one that he cannot see: the name is all that he learns.
        for (name, taken) in [("#General", "general"), ("old", "old"), ("money", "money")] {
            let e = ben.fails("channel.create", json!({"name": name})).await;
            let message = format!("There is already a channel called #{taken}.");
            assert_eq!((e.status, e.code.as_str(), e.message), (409, "conflict", message));
            assert_eq!(e.field.as_deref(), Some("name"));
        }
        assert!(events.up_to_now().await.is_empty());

        let topic = "é".repeat(300);
        assert_eq!(ben.call("channel.create", json!({"name": "plans", "topic": topic})).await["topic"], topic);
    }
}

mod list {
    use serde_json::{Value, json};

    use crate::ops::refused_without_a_session;
    use crate::server::{TestServer, nothing};

    /// The name of each, and whether the caller is in it.
    fn rows(list: &Value) -> Value {
        let row = |channel: &Value| json!([channel["name"], channel.get("me").is_some()]);
        list["items"].as_array().unwrap().iter().map(row).collect()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        for (client, name, kind) in
            [(&ada, "old", "public"), (&ada, "plans", "public"), (&ada, "money", "private"), (&ben, "his", "private")]
        {
            client.call("channel.create", json!({"name": name, "kind": kind})).await;
        }
        ada.call("channel.archive", json!({"channel": "old"})).await;

        // Every public one, and his own private one. Hers is not there, and nothing says that it is.
        let list = ben.call("channel.list", nothing()).await;
        assert_eq!(rows(&list), json!([["general", true], ["plans", false], ["his", true]]));
        let envelope = json!([list["count"], list["limit"], list["truncated"], list["next_cursor"]]);
        assert_eq!(envelope, json!([3, 200, false, null]));
        for channel in list["items"].as_array().unwrap() {
            assert_eq!(&ben.channel(json!(channel["id"])).await, channel);
        }
        let all = ben.call("channel.list", json!({"include_archived": true})).await;
        assert_eq!(rows(&all), json!([["general", true], ["old", false], ["plans", false], ["his", true]]));
        assert_eq!(all["items"][1]["archived_at"], s.clock().now().0);

        let page = async |cursor: &Value| ben.call("channel.list", json!({"limit": 2, "cursor": cursor})).await;
        let first = page(&Value::Null).await;
        assert_eq!((rows(&first), &first["truncated"]), (json!([["general", true], ["plans", false]]), &json!(true)));
        let last = page(&first["next_cursor"]).await;
        assert_eq!((rows(&last), &last["next_cursor"]), (json!([["his", true]]), &Value::Null));
        // Admins see no more than anyone else.
        assert_eq!(
            rows(&s.owner().call("channel.list", nothing()).await),
            json!([["general", true], ["plans", false]])
        );
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.list", nothing()).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (input, field) in [
            (json!({"limit": 0}), Some("limit")),
            (json!({"cursor": "x"}), Some("cursor")),
            (json!({"include_archived": "yes"}), Some("include_archived")),
            (json!({"kind": "private"}), Some("kind")),
        ] {
            let e = ada.fails("channel.list", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", field), "{input}");
        }
        assert_eq!(ada.call("channel.list", json!({"limit": 1001})).await["limit"], 1000);
    }
}

mod show {
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, no_such_channel, refused_without_a_session};
    use crate::server::TestServer;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let plans = ada.call("channel.create", json!({"name": "plans"})).await;
        for channel in [plans["id"].clone(), json!("plans"), json!("#Plans"), json!(plans["id"].to_string())] {
            assert_eq!(ada.channel(json!(channel)).await, plans);
        }
        // Who is not in it reads the same, without a place of their own.
        let mut his = plans;
        his.as_object_mut().unwrap().remove("me");
        assert_eq!(ben.channel(json!("plans")).await, his);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.show", json!({"channel": "general"})).await;
        hidden_from_outsiders("channel.show", json!({})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.show", json!({})).await;
    }
}

mod update {
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::TestServer;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
        let mut plans = ada.call("channel.create", json!({"name": "plans", "topic": "What we build"})).await;
        let mut events = ben.events().await;
        let update = async |client: &crate::server::Client, input| client.call("channel.update", input).await;

        // Whoever is in it, a bot too.
        bot.call("channel.join", json!({"channel": "plans"})).await;
        plans["member_count"] = json!(2);
        plans["name"] = json!("road-map");
        let answer = update(&bot, json!({"channel": "plans", "name": "Road map"})).await;
        assert_eq!((&answer["name"], &answer["topic"]), (&json!("road-map"), &json!("What we build")));
        assert_eq!(ada.channel(json!("road-map")).await, plans);
        plans["topic"] = json!("Next year");
        assert_eq!(update(&ada, json!({"channel": "road-map", "topic": " Next  year"})).await, plans);
        // What it is already: that works, and there is nothing to tell.
        for input in [json!({}), json!({"name": "#Road  Map"}), json!({"topic": "Next year", "name": "road-map"})] {
            let mut input = input;
            input["channel"] = plans["id"].clone();
            assert_eq!(update(&ada, input).await, plans);
        }
        plans["topic"] = json!("");
        assert_eq!(update(&ada, json!({"channel": "road-map", "topic": ""})).await, plans);

        // Also those who are not in it are told: a public channel is in everyone's list.
        let told = events.up_to_now().await;
        assert_eq!(types(&told), ["channel.updated"; 3]);
        plans.as_object_mut().unwrap().remove("me");
        assert_eq!(told[2]["data"], json!({"channel": plans}));
        // The name is free again.
        ben.call("channel.create", json!({"name": "plans"})).await;
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.update", json!({"channel": "general", "topic": "x"})).await;
        hidden_from_outsiders("channel.update", json!({"topic": "x"})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let plans = ada.call("channel.create", json!({"name": "plans"})).await;
        let mut events = ben.events().await;
        // An admin has to join like everyone else.
        for client in [&ben, &s.admin("cleo").await] {
            let e = client.fails("channel.update", json!({"channel": "plans", "name": "general"})).await;
            is(e, 403, "Join #plans first.");
        }
        assert_eq!(ada.channel(json!("plans")).await, plans);
        assert!(events.up_to_now().await.is_empty());

        ada.call("channel.archive", json!({"channel": "plans"})).await;
        is(ada.fails("channel.update", json!({"channel": "plans", "topic": "x"})).await, 409, "#plans is archived.");
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.update", json!({"topic": "x"})).await;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        s.private("money", &[1]).await;
        for (input, message, field) in [
            (json!({"channel": 999, "name": ""}), "Enter a name.", "name"),
            (json!({"channel": 999, "topic": "é".repeat(301)}), "Use at most 300 characters.", "topic"),
        ] {
            let e = ada.fails("channel.update", input).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some(field)));
        }
        let e = ada.fails("channel.update", json!({"channel": "general", "name": "Money"})).await;
        assert_eq!((e.status, e.field.as_deref()), (409, Some("name")));
        assert_eq!(e.message, "There is already a channel called #money.");
        assert_eq!(ada.call("channel.show", json!({"channel": s.general})).await["name"], "general");
    }
}

mod archive {
    use std::time::Duration;

    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::TestServer;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, cleo) = (s.member("ada").await, s.member("ben").await, s.admin("cleo").await);
        let mut plans = ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.create", json!({"name": "fair"})).await;
        let mut events = ben.events().await;

        // Whoever made it. Its people stay in it.
        plans["archived_at"] = json!(s.clock().now());
        assert_eq!(ada.call("channel.archive", json!({"channel": "plans"})).await, plans);
        // An admin too, who need not be in it. The second time nothing changes, and nobody is told.
        let fair = cleo.call("channel.archive", json!({"channel": "fair"})).await;
        assert_eq!((&fair["archived_at"], fair.get("me")), (&plans["archived_at"], None));
        s.clock().advance(Duration::from_secs(60));
        assert_eq!(ada.call("channel.archive", json!({"channel": "plans"})).await, plans);

        let told = events.up_to_now().await;
        assert_eq!(types(&told), ["channel.archived"; 2]);
        plans.as_object_mut().unwrap().remove("me");
        assert_eq!(told[0]["data"], json!({"channel": plans}));
        // It can still be read.
        assert_eq!(ben.channel(json!("plans")).await, plans);
        assert_eq!(ben.call("channel.list_members", json!({"channel": "plans"})).await["count"], 1);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.archive", json!({"channel": "general"})).await;
        hidden_from_outsiders("channel.archive", json!({})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        let mut events = ada.events().await;
        let e = ben.fails("channel.archive", json!({"channel": "plans"})).await;
        is(e, 403, "Only an admin can do this, or the person who made #plans.");
        // Where everyone starts, whatever it is called.
        ada.call("channel.update", json!({"channel": "general", "name": "lobby"})).await;
        assert_eq!(events.up_to_now().await.len(), 1);
        let e = s.owner().fails("channel.archive", json!({"channel": "lobby"})).await;
        is(e, 409, "Everyone starts in #lobby. It stays open.");
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.archive", json!({})).await;
    }
}

mod unarchive {
    use serde_json::json;

    use crate::ops::{is, no_such_channel, refused_without_a_session, types};
    use crate::server::TestServer;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, cleo) = (s.member("ada").await, s.member("ben").await, s.admin("cleo").await);
        let plans = ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        let mut events = ben.events().await;

        let mut open = plans.clone();
        open.as_object_mut().unwrap().remove("me");
        for _ in 0..2 {
            assert_eq!(cleo.call("channel.unarchive", json!({"channel": "plans"})).await, open);
        }
        let told = events.up_to_now().await;
        assert_eq!(types(&told), ["channel.unarchived"], "once");
        assert_eq!(told[0]["data"], json!({"channel": open}));
        assert_eq!(ada.channel(json!("plans")).await, plans);

        // A private one, by an admin who is in it.
        let money = s.private("money", &[cleo.id]).await;
        cleo.call("channel.archive", json!({"channel": money})).await;
        assert_eq!(cleo.call("channel.unarchive", json!({"channel": money})).await["archived_at"], json!(null));
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.unarchive", json!({"channel": "general"})).await;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        // Who made it can close it, and only an admin opens it again.
        for channel in ["plans", "nothing"] {
            is(ada.fails("channel.unarchive", json!({"channel": channel})).await, 403, "Only an admin can do this.");
        }
        let money = s.private("money", &[ada.id]).await;
        ada.call("channel.archive", json!({"channel": money})).await;
        let none = s.owner().fails("channel.unarchive", json!({"channel": 999})).await;
        assert_eq!(s.owner().fails("channel.unarchive", json!({"channel": money})).await, none);
        assert_eq!(none.status, 404);
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.unarchive", json!({})).await;
    }
}

mod join {
    use std::time::Duration;

    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut plans = ada.call("channel.create", json!({"name": "plans"})).await;
        let (mut hers, mut his, mut other) = (ada.events().await, ben.events().await, s.owner().events().await);

        plans["member_count"] = json!(2);
        assert_eq!(ben.call("channel.join", json!({"channel": "#plans"})).await, plans);
        assert_eq!(ben.call("client.boot", nothing()).await["channels"][1], plans);
        // The others in it hear that he came, and he hears of his place.
        let me = plans.as_object_mut().unwrap().remove("me");
        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["member.joined", "read.updated"]);
        assert_eq!(heard[0]["data"], json!({"channel": plans, "user_id": ben.id, "by_user_id": ben.id}));
        assert_eq!(heard[1]["data"], json!({"membership": me}));
        assert_eq!(hers.up_to_now().await, heard[..1]);
        assert!(other.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let first = ben.call("channel.join", json!({"channel": "plans"})).await;
        let mut events = ben.events().await;
        s.clock().advance(Duration::from_secs(60));
        assert_eq!(ben.call("channel.join", json!({"channel": "plans"})).await, first);
        assert!(events.up_to_now().await.is_empty());
        let since = &ben.call("channel.list_members", json!({"channel": "plans"})).await["items"][1]["joined_at"];
        assert_ne!(since, &json!(s.clock().now()), "it is as if he had joined only now");
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.join", json!({"channel": "general"})).await;
        hidden_from_outsiders("channel.join", json!({})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        is(ben.fails("channel.join", json!({"channel": "plans"})).await, 409, "#plans is archived.");
        assert_eq!(ben.call("channel.show", json!({"channel": "plans"})).await["member_count"], 1);
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.join", json!({})).await;
    }
}

mod leave {
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut plans = ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        let start = ben.call("client.boot", nothing()).await["seq"].as_i64().unwrap();
        let (mut hers, mut his, mut other) = (ada.events().await, ben.events().await, s.owner().events().await);

        // The second time he is not in it, and nothing changes.
        for _ in 0..2 {
            assert_eq!(ben.call("channel.leave", json!({"channel": "plans"})).await, nothing());
        }
        plans.as_object_mut().unwrap().remove("me");
        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["member.left"]);
        assert_eq!(heard[0]["data"], json!({"channel": plans, "user_id": ben.id, "by_user_id": ben.id}));
        assert_eq!(hers.up_to_now().await, heard);
        assert!(other.up_to_now().await.is_empty());
        // Also when his connection was gone in that moment.
        let missed = ben.events_since(start).await.until(|e| e["type"] == "ping").await;
        assert_eq!(types(&missed)[0], "member.left");

        assert_eq!(ben.channel(json!("plans")).await, plans);
        assert_eq!(ben.call("client.boot", nothing()).await["channels"].as_array().unwrap().len(), 1);
        // One that is archived can be left.
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        ada.call("channel.leave", json!({"channel": "plans"})).await;
        assert_eq!(ada.call("channel.show", json!({"channel": "plans"})).await["member_count"], 0);
    }

    /// Who comes back starts over: how far they had read and what they wanted to hear of it left with them.
    #[tokio::test]
    async fn forgets_your_place() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let new = ada.call("channel.create", json!({"name": "plans"})).await;
        let set = "UPDATE members SET last_read_id = 7, notify = 'none' WHERE channel_id = ?1 AND user_id = ?2";
        let (plans, id) = (new["id"].as_i64().unwrap(), ada.id);
        assert_eq!(s.app.store.write(move |tx, _| Ok(tx.execute(set, [plans, id])?)).await.unwrap(), 1);
        let me = ada.call("channel.show", json!({"channel": "plans"})).await["me"].clone();
        assert_eq!((&me["last_read_id"], &me["notify"]), (&json!(7), &json!("none")));

        ada.call("channel.leave", json!({"channel": "plans"})).await;
        assert_eq!(ada.call("channel.join", json!({"channel": "plans"})).await["me"], new["me"]);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.leave", json!({"channel": "general"})).await;
        hidden_from_outsiders("channel.leave", json!({})).await;

        let s = TestServer::start().await;
        let mut events = s.owner().events().await;
        for client in [s.member("ada").await, s.owner()] {
            let e = client.fails("channel.leave", json!({"channel": "general"})).await;
            is(e, 409, "Everyone starts in #general. Nobody can leave it.");
        }
        assert_eq!(s.owner().call("channel.show", json!({"channel": 1})).await["member_count"], 2);
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.leave", json!({})).await;
    }
}

mod list_members {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::ops::{hidden_from_outsiders, no_such_channel, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    fn ids(list: &Value) -> Vec<i64> {
        list["items"].as_array().unwrap().iter().map(|member| member["user_id"].as_i64().unwrap()).collect()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, _, ben) = (s.member("ada").await, s.gone("gus").await, s.member("ben").await);
        // It is in no channel and may look into a public one. Whoever is deactivated is left out.
        let bot = s.bot("bot").await;
        let now = s.clock().now();
        let items = [1, ada.id, ben.id].map(|id| json!({"user_id": id, "joined_at": now}));
        let expected = json!({
            "items": items, "count": 3, "limit": 200, "truncated": false, "next_cursor": null,
        });
        for channel in
            [json!(s.general), json!(s.general.to_string()), json!("general"), json!("#general"), json!(" #General ")]
        {
            assert_eq!(bot.call("channel.list_members", json!({"channel": channel})).await, expected, "{channel}");
        }

        let page = async |cursor: &Value| {
            ada.call("channel.list_members", json!({"channel": "general", "limit": 2, "cursor": cursor})).await
        };
        let first = page(&Value::Null).await;
        assert_eq!((ids(&first), &first["truncated"]), (vec![1, ada.id], &json!(true)));
        let last = page(&first["next_cursor"]).await;
        assert_eq!((ids(&last), &last["truncated"], &last["next_cursor"]), (vec![ben.id], &json!(false), &json!(null)));

        // Only the people of this one, for those who are in it.
        let secret = s.private("secret", &[ben.id, bot.id]).await;
        for channel in [json!(secret), json!("secret")] {
            assert_eq!(ids(&ben.call("channel.list_members", json!({"channel": channel})).await), [ben.id, bot.id]);
        }
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.list_members", json!({"channel": "general"})).await;
        hidden_from_outsiders("channel.list_members", json!({})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.list_members", json!({})).await;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (input, field) in [
            // Said before anything about the channel.
            (json!({"channel": 999, "limit": 0}), Some("limit")),
            (json!({"channel": 999, "cursor": "x"}), Some("cursor")),
            (nothing(), Some("channel")),
        ] {
            let e = ada.fails("channel.list_members", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", field), "{input}");
        }
        assert_eq!(ada.call("channel.list_members", json!({"channel": 1, "limit": 1001})).await["limit"], 1000);
    }
}

mod add_member {
    use std::time::Duration;

    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
        let mut money = ada.call("channel.create", json!({"name": "money", "kind": "private"})).await;
        let said = ada.call("message.send", json!({"channel": "money", "text": "Between us"})).await;
        let (mut hers, mut his, mut other) = (ada.events().await, ben.events().await, s.owner().events().await);

        s.clock().advance(Duration::from_secs(60));
        let member = ada.call("channel.add_member", json!({"channel": "money", "user": "@ben"})).await;
        assert_eq!(member, json!({"user_id": ben.id, "joined_at": s.clock().now()}));
        // He has all of the past, and none of it is unread.
        assert_eq!(ben.call("message.list", json!({"channel": "money"})).await["items"], json!([said]));
        let me = ben.call("channel.show", json!({"channel": "money"})).await["me"].clone();
        assert_eq!((&me["last_read_id"], &me["unread_count"]), (&said["id"], &json!(0)));

        money.as_object_mut().unwrap().remove("me");
        money["member_count"] = json!(2);
        for (key, of) in [("last_message_id", "id"), ("last_message_at", "created_at")] {
            money[key] = said[of].clone();
        }
        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["member.joined", "read.updated"]);
        assert_eq!(heard[0]["data"], json!({"channel": money, "user_id": ben.id, "by_user_id": ada.id}));
        assert_eq!(heard[1]["data"], json!({"membership": me}));
        assert_eq!(hers.up_to_now().await, heard[..1]);
        // From here on he hears what is said, and he can add the next one, a bot too.
        ada.call("message.send", json!({"channel": "money", "text": "Welcome"})).await;
        ben.call("channel.add_member", json!({"channel": "money", "user": bot.id})).await;
        assert_eq!(types(&his.up_to_now().await), ["message.created", "member.joined"]);
        assert_eq!(bot.call("client.boot", nothing()).await["channels"][0]["name"], "money");
        assert!(other.up_to_now().await.is_empty());

        // A public one works the same.
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.add_member", json!({"channel": "plans", "user": "ben"})).await;
        assert_eq!(ben.call("channel.show", json!({"channel": "plans"})).await["me"]["unread_count"], 0);
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let money = s.private("money", &[ada.id, ben.id]).await;
        let first = ada.call("channel.list_members", json!({"channel": money})).await["items"][1].clone();
        let mut events = ben.events().await;
        s.clock().advance(Duration::from_secs(60));
        assert_eq!(ada.call("channel.add_member", json!({"channel": money, "user": "ben"})).await, first);
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.add_member", json!({"channel": "general", "user": 1})).await;
        hidden_from_outsiders("channel.add_member", json!({"user": 1})).await;

        let s = TestServer::start().await;
        let (ada, ben, gus) = (s.member("ada").await, s.member("ben").await, s.gone("gus").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let mut events = ada.events().await;
        // Not himself either: that is `channel.join`. And an admin has to join like everyone else.
        for client in [&ben, &s.admin("cleo").await] {
            let e = client.fails("channel.add_member", json!({"channel": "plans", "user": "ben"})).await;
            is(e, 403, "Join #plans first.");
        }
        let e = ada.fails("channel.add_member", json!({"channel": "plans", "user": gus.id})).await;
        assert_eq!(e.code, "conflict");
        is(e, 409, "gus is deactivated.");
        assert!(events.up_to_now().await.is_empty());
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        let e = ada.fails("channel.add_member", json!({"channel": "plans", "user": "ben"})).await;
        is(e, 409, "#plans is archived.");
        assert_eq!(ada.call("channel.show", json!({"channel": "plans"})).await["member_count"], 1);
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.add_member", json!({"user": 1})).await;

        let s = TestServer::start().await;
        for user in [json!(0), json!(999), json!("nobody"), json!("")] {
            let e = s.owner().fails("channel.add_member", json!({"channel": "general", "user": user})).await;
            is(e, 404, "That person doesn’t exist.");
        }
        for input in [json!({"channel": "general"}), json!({"channel": "general", "user": [1]})] {
            assert_eq!(s.owner().fails("channel.add_member", input).await.status, 400);
        }
    }
}

mod remove_member {
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let mut money = ada.call("channel.create", json!({"name": "money", "kind": "private"})).await;
        for user in ["ben", "cara"] {
            ada.call("channel.add_member", json!({"channel": "money", "user": user})).await;
        }
        let said = ada.call("message.send", json!({"channel": "money", "text": "Between us"})).await;
        let start = ben.call("client.boot", nothing()).await["seq"].as_i64().unwrap();
        let (mut hers, mut his, mut other) = (cara.events().await, ben.events().await, s.owner().events().await);

        // The second time he is not in it, and nothing changes.
        for _ in 0..2 {
            assert_eq!(ada.call("channel.remove_member", json!({"channel": "money", "user": "ben"})).await, nothing());
        }
        ada.call("message.send", json!({"channel": "money", "text": "He is gone"})).await;
        ada.call("channel.update", json!({"channel": "money", "name": "savings"})).await;

        money.as_object_mut().unwrap().remove("me");
        money["member_count"] = json!(2);
        for (key, of) in [("last_message_id", "id"), ("last_message_at", "created_at")] {
            money[key] = said[of].clone();
        }
        // It is the last that he hears, also when his connection was gone in that moment.
        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["member.left"]);
        assert_eq!(heard[0]["data"], json!({"channel": money, "user_id": ben.id, "by_user_id": ada.id}));
        let missed = ben.events_since(start).await.until(|e| e["type"] == "ping").await;
        assert_eq!(missed[0], heard[0]);
        assert!(!types(&missed).iter().any(|name| name.starts_with("message") || name.starts_with("channel")));
        let others = hers.up_to_now().await;
        assert_eq!(types(&others), ["member.left", "message.created", "channel.updated"]);
        assert_eq!(others[0], heard[0]);
        assert!(other.up_to_now().await.is_empty());

        let none = ben.fails("channel.show", json!({"channel": 999})).await;
        for channel in [money["id"].clone(), json!("money"), json!("savings")] {
            for op in ["channel.show", "channel.list_members", "message.list", "channel.join"] {
                assert_eq!(ben.fails(op, json!({"channel": channel})).await, none, "{op}");
            }
        }
        assert_eq!(ben.fails("message.show", json!({"message_id": said["id"]})).await.status, 404);
        assert_eq!(ben.call("client.boot", nothing()).await["channels"].as_array().unwrap().len(), 1);
    }

    /// An admin of a public one need not be in it, and everyone may take out themselves: that is `channel.leave`.
    #[tokio::test]
    async fn by_an_admin_and_by_oneself() {
        let s = TestServer::start().await;
        let (ada, ben, cleo) = (s.member("ada").await, s.member("ben").await, s.admin("cleo").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        cleo.call("channel.remove_member", json!({"channel": "plans", "user": ben.id})).await;
        assert_eq!(ben.call("channel.show", json!({"channel": "plans"})).await.get("me"), None);

        ben.call("channel.join", json!({"channel": "plans"})).await;
        let mut events = ben.events().await;
        ben.call("channel.remove_member", json!({"channel": "plans", "user": "@ben"})).await;
        let heard = events.up_to_now().await;
        assert_eq!((&heard[0]["type"], &heard[0]["data"]["by_user_id"]), (&json!("member.left"), &json!(ben.id)));
        // An archived one too.
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        ada.call("channel.remove_member", json!({"channel": "plans", "user": "ada"})).await;
        assert_eq!(ada.call("channel.show", json!({"channel": "plans"})).await["member_count"], 0);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.remove_member", json!({"channel": "general", "user": 1})).await;
        hidden_from_outsiders("channel.remove_member", json!({"user": 1})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        let mut events = ada.events().await;
        let e = ben.fails("channel.remove_member", json!({"channel": "plans", "user": "ada"})).await;
        is(e, 403, "Only an admin can do this, or the person who made #plans.");
        for user in ["ada", "olga"] {
            let e = s.owner().fails("channel.remove_member", json!({"channel": "general", "user": user})).await;
            assert_eq!(e.code, "conflict");
            is(e, 409, "Everyone starts in #general. Nobody can leave it.");
        }
        assert!(events.up_to_now().await.is_empty());
    }

    /// Everyone starts in `general`, and a bot does not: somebody put it there, or it went there itself.
    #[tokio::test]
    async fn a_bot_out_of_general() {
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
        let cleo = s.admin("cleo").await;
        let input = json!({"channel": "general", "user": "bot"});
        let is_in = async || bot.call("channel.show", json!({"channel": "general"})).await["me"].is_object();
        for _ in 0..2 {
            ada.call("channel.add_member", input.clone()).await;
            assert!(is_in().await);
            let e = ben.fails("channel.remove_member", input.clone()).await;
            is(e, 403, "Only an admin can do this, or the person who made #general.");
            cleo.call("channel.remove_member", input.clone()).await;
            assert!(!is_in().await);
            bot.call("channel.join", json!({"channel": "general"})).await;
            bot.call("channel.leave", json!({"channel": "general"})).await;
            assert!(!is_in().await);
        }
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.remove_member", json!({"user": 1})).await;

        let s = TestServer::start().await;
        for user in [json!(999), json!("nobody")] {
            let e = s.owner().fails("channel.remove_member", json!({"channel": "general", "user": user})).await;
            is(e, 404, "That person doesn’t exist.");
        }
    }
}

mod mark_read {
    use serde_json::{Value, json};

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{Client, TestServer, nothing};

    /// The id of a new message in `#general`.
    async fn said(by: &Client, text: &str) -> Value {
        by.call("message.send", json!({"channel": "general", "text": text})).await["id"].clone()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let first = said(&ada, "one").await;
        for text in ["two", "three"] {
            said(&ada, text).await;
        }
        // His own is not unread for him.
        let newest = said(&ben, "four").await;
        let start = ben.call("client.boot", nothing()).await["seq"].as_i64().unwrap();
        let (mut hers, mut his, mut tab) =
            (ada.events().await, ben.events().await, ben.with_session().await.events().await);

        let place = |read: &Value, unread: u32| {
            json!({
                "channel_id": s.general, "last_read_id": read, "notify": "default", "unread_count": unread,
                "mention_count": 0, "unread_thread_ids": [], "counted_to": newest,
            })
        };
        let one = ben.call("channel.mark_read", json!({"channel": "#general", "message_id": first})).await;
        assert_eq!(one, place(&first, 2));
        // Without a message: all that is there.
        let all = ben.call("channel.mark_read", json!({"channel": s.general})).await;
        assert_eq!(all, place(&newest, 0));
        assert_eq!(ben.call("channel.show", json!({"channel": 1})).await["me"], all);

        // His other tab hears it too, and nobody else does: how far somebody has read is their own.
        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["read.updated", "read.updated"]);
        assert_eq!([&heard[0]["data"], &heard[1]["data"]], [&json!({"membership": one}), &json!({"membership": all})]);
        assert_eq!(heard[0]["seq"].as_i64().unwrap() + 1, heard[1]["seq"].as_i64().unwrap());
        assert_eq!(tab.up_to_now().await, heard);
        assert!(hers.up_to_now().await.is_empty());
        let missed = ada.events_since(start).await.until(|e| e["type"] == "ping").await;
        assert!(!types(&missed).contains(&"read.updated"));
        assert_eq!(ada.call("channel.show", json!({"channel": 1})).await["me"]["last_read_id"], 0);
    }

    /// The mark moves forward only.
    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let (first, last) = (said(&ada, "one").await, said(&ada, "two").await);
        let mut events = ben.events().await;
        let read = ben.call("channel.mark_read", json!({"channel": 1})).await;
        assert_eq!((&read["last_read_id"], &read["unread_count"]), (&last, &json!(0)));
        for input in [
            json!({"channel": 1}),
            json!({"channel": 1, "message_id": last}),
            json!({"channel": 1, "message_id": first}),
        ] {
            assert_eq!(ben.call("channel.mark_read", input).await, read);
        }
        assert_eq!(types(&events.up_to_now().await), ["read.updated"]);
        // And where nothing has been said there is nothing to mark.
        ben.call("channel.create", json!({"name": "plans"})).await;
        events.up_to_now().await;
        assert_eq!(ben.call("channel.mark_read", json!({"channel": "plans"})).await["last_read_id"], 0);
        assert!(events.up_to_now().await.is_empty());
    }

    /// One that is deleted still is a place, and an archived channel can be read.
    #[tokio::test]
    async fn up_to_a_deleted_message_in_an_archived_channel() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        ben.call("channel.join", json!({"channel": "plans"})).await;
        let mut ids = Vec::new();
        for text in ["one", "two", "three"] {
            ids.push(ada.call("message.send", json!({"channel": "plans", "text": text})).await["id"].clone());
        }
        ada.call("message.delete", json!({"message_id": ids[1]})).await;
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        assert_eq!(ben.call("channel.show", json!({"channel": "plans"})).await["me"]["unread_count"], 2);
        let read = ben.call("channel.mark_read", json!({"channel": "plans", "message_id": ids[1]})).await;
        assert_eq!((&read["last_read_id"], &read["unread_count"]), (&ids[1], &json!(1)));
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.mark_read", json!({"channel": "general"})).await;
        hidden_from_outsiders("channel.mark_read", json!({})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        is(ben.fails("channel.mark_read", json!({"channel": "plans"})).await, 403, "Join #plans first.");
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.mark_read", json!({})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let general = said(&ada, "one").await;
        for (name, kind) in [("plans", "public"), ("money", "private")] {
            ada.call("channel.create", json!({"name": name, "kind": kind})).await;
        }
        let of = async |channel: &str| {
            ada.call("message.send", json!({"channel": channel, "text": "Hello"})).await["id"].clone()
        };
        let (plans, money) = (of("plans").await, of("money").await);
        let mut events = ben.events().await;
        let e = ben.fails("channel.mark_read", json!({"channel": 1, "message_id": plans})).await;
        assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some("message_id")));
        assert_eq!(e.message, "That message is in another channel.");
        // One that he may not know of is as if it was not there.
        for id in [&money, &json!(0), &json!(-1), &json!(999)] {
            let e = ben.fails("channel.mark_read", json!({"channel": 1, "message_id": id})).await;
            is(e, 404, "That message is gone.");
        }
        for (input, field) in [
            (nothing(), "channel"),
            (json!({"channel": 1, "message_id": "1"}), "message_id"),
            (json!({"channel": 1, "up_to": general}), "up_to"),
        ] {
            let e = ben.fails("channel.mark_read", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        assert!(events.up_to_now().await.is_empty());
        assert_eq!(ben.call("channel.show", json!({"channel": 1})).await["me"]["last_read_id"], 0);
    }
}

mod set_notify {
    use moot_api::ChannelKind;
    use moot_server::store;
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("message.send", json!({"channel": "general", "text": "Hello @ben"})).await;
        let start = ben.call("client.boot", nothing()).await["seq"].as_i64().unwrap();
        let (mut hers, mut his, mut tab) =
            (ada.events().await, ben.events().await, ben.with_session().await.events().await);

        // Its counts go on, also of one that he hears nothing of.
        let place = |notify: &str| {
            json!({
                "channel_id": s.general, "last_read_id": 0, "notify": notify, "unread_count": 1, "mention_count": 1,
                "unread_thread_ids": [], "counted_to": 1,
            })
        };
        let levels = ["none", "all", "mentions", "default"];
        for notify in levels {
            let input = json!({"channel": "#general", "notify": notify});
            assert_eq!(ben.call("channel.set_notify", input).await, place(notify));
            assert_eq!(ben.call("channel.show", json!({"channel": 1})).await["me"], place(notify));
        }
        assert_eq!(ada.call("channel.show", json!({"channel": 1})).await["me"]["notify"], "default");

        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["notify.updated"; 4]);
        for (event, notify) in heard.iter().zip(levels) {
            assert_eq!(event["data"], json!({"notify": "mentions", "membership": place(notify)}));
        }
        // His other tab hears it, and nobody else, now or later.
        assert_eq!(tab.up_to_now().await, heard);
        assert!(hers.up_to_now().await.is_empty());
        let missed = ada.events_since(start).await.until(|e| e["type"] == "ping").await;
        assert!(!types(&missed).contains(&"notify.updated"));
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let ben = s.member("ben").await;
        let mut events = ben.events().await;
        for input in [json!({"channel": 1, "notify": "none"}), json!({"channel": 1, "notify": "default"})] {
            let first = ben.call("channel.set_notify", input.clone()).await;
            assert_eq!(ben.call("channel.set_notify", input).await, first);
        }
        assert_eq!(types(&events.up_to_now().await), ["notify.updated"; 2]);
    }

    #[tokio::test]
    async fn also_in_a_direct_message_and_an_archived_channel_and_gone_with_who_leaves() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let dm = ada.call("dm.open", json!({"users": ["ben"]})).await["id"].clone();
        assert_eq!(ben.call("channel.set_notify", json!({"channel": dm, "notify": "none"})).await["notify"], "none");
        let plans = s.channel(ChannelKind::Public, "plans", &[ada.id, ben.id]).await;
        ada.call("channel.archive", json!({"channel": plans})).await;
        assert_eq!(ben.call("channel.set_notify", json!({"channel": plans, "notify": "all"})).await["notify"], "all");
        ben.call("channel.leave", json!({"channel": plans})).await;
        s.owner().call("channel.unarchive", json!({"channel": plans})).await;
        assert_eq!(ben.call("channel.join", json!({"channel": plans})).await["me"]["notify"], "default");
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("channel.set_notify", json!({"channel": "general", "notify": "none"})).await;
        hidden_from_outsiders("channel.set_notify", json!({"notify": "none"})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let e = ben.fails("channel.set_notify", json!({"channel": "plans", "notify": "none"})).await;
        is(e, 403, "Join #plans first.");
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("channel.set_notify", json!({"notify": "none"})).await;

        let s = TestServer::start().await;
        let ben = s.member("ben").await;
        let mut events = ben.events().await;
        for (input, field) in [
            (nothing(), "channel"),
            (json!({"channel": 1, "notify": "loud"}), "notify"),
            (json!({"channel": 1, "level": "none"}), "level"),
        ] {
            let e = ben.fails("channel.set_notify", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        // Nobody chooses the default by forgetting to choose.
        for input in [json!({"channel": 1}), json!({"channel": 1, "notify": null})] {
            let e = ben.fails("channel.set_notify", input).await;
            let say = "notify is missing. It is all, mentions, none or default.";
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, say, Some("notify")));
        }
        assert!(events.up_to_now().await.is_empty());
    }

    /// The table of contract.md, section 6, "Who is notified". Ada writes; Ben and Cara have the level of the column.
    #[tokio::test]
    async fn who_is_notified() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
        let (gone, bot) = (s.gone("gus").await, s.bot("bot").await);
        let plans = s.channel(ChannelKind::Public, "plans", &[ada.id, ben.id, cara.id, gone.id, bot.id]).await;
        s.member("eve").await; // she is not in it
        let dm = ada.call("dm.open", json!({"users": ["ben"]})).await["id"].as_i64().unwrap();
        let say = async |channel: i64, text: &str, thread: Option<i64>| {
            let sent = ada.call("message.send", json!({"channel": channel, "text": text, "thread_id": thread})).await;
            sent["id"].as_i64().unwrap()
        };
        let own = say(plans, "Lunch?", None).await;
        let his = ben.call("message.send", json!({"channel": plans, "text": "Tea?"})).await["id"].as_i64().unwrap();
        let question = say(plans, "Coffee?", None).await;
        let (ben, both, none) = (&[ben.id][..], &[ben.id, cara.id][..], &[][..]);
        // What she wrote, and who is notified of it at `all`, `mentions` and `none`.
        let table = [
            (say(plans, "@ben, @gus, @bot and @eve", None).await, [both, ben, none]),
            (say(plans, "@channel", None).await, [both, both, none]),
            (say(plans, "@channel", Some(own)).await, [both, both, none]),
            (say(dm, "Hello", None).await, [ben, ben, none]),
            (say(plans, "Yes", Some(his)).await, [ben, ben, none]),
            (say(plans, "Hello", None).await, [both, none, none]),
            (say(plans, "Nobody?", Some(question)).await, [none, none, none]),
        ];
        for (column, level) in ["all", "mentions", "none"].into_iter().enumerate() {
            // The channel's own level counts before the person's.
            let other = if level == "none" { "all" } else { "none" };
            for (of_channel, of_person) in [(None, level), (Some(level), other)] {
                let set = s.app.store.write(move |tx, _| {
                    tx.execute("UPDATE members SET notify = ?1", [of_channel])?;
                    tx.execute("UPDATE users SET notify = ?1", [of_person])?;
                    Ok(())
                });
                set.await.unwrap();
                for (id, who) in table {
                    let notified = s.app.store.read(move |tx| store::notified(tx, id)).await.unwrap();
                    assert_eq!(notified, who[column], "message {id}, {of_channel:?} here and {of_person} everywhere");
                }
            }
        }
    }
}
