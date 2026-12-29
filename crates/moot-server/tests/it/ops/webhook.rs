mod create {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::json;

    use crate::ops::{is, needs_another_key, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
        let mut events = ada.events().await;
        let input = json!({"kind": "incoming", "name": "  Workshop   bot ", "channel": "#general"});
        let made = ben.call("webhook.create", input).await;
        let bot = ben.id + 1;
        let webhook = json!({
            "id": 1, "kind": "incoming", "name": "Workshop bot", "channel_id": s.general, "user_id": bot, "host": null,
            "created_by": ben.id, "created_at": s.clock().now().0,
            "arrived_at": null, "failed_at": null, "reason": null, "waiting": 0, "last_hour": 0,
        });
        assert_eq!((&made["webhook"], &made["secret"]), (&webhook, &json!(null)));
        let url = made["post_url"].as_str().unwrap();
        let token = url.strip_prefix(&format!("http://localhost:{}/test/hooks/", s.addr.port())).unwrap();
        assert_eq!(token.len(), 43, "{url}");

        // Its bot comes in as anybody does, but by hand of whoever made it.
        let heard = events.up_to_now().await;
        assert_eq!(types(&heard), ["user.created", "member.joined"]);
        let user = &heard[0]["data"]["user"];
        assert_eq!((&user["id"], &user["kind"], &user["role"]), (&json!(bot), &json!("bot"), &json!("member")));
        assert_eq!((&user["handle"], &user["name"]), (&json!("workshop-bot"), &json!("Workshop bot")));
        assert_eq!((&heard[1]["data"]["user_id"], &heard[1]["data"]["by_user_id"]), (&json!(bot), &json!(ben.id)));
        let stored = "SELECT json_group_array(type) FROM (SELECT type FROM events ORDER BY seq LIMIT 3)";
        assert_eq!(s.ask(stored).await, json!(["user.created", "member.joined", "read.updated"]));
    }

    #[tokio::test]
    async fn outgoing() {
        let s = TestServer::start().await;
        let ben = s.host("ben").await;
        let mut events = ben.events().await;
        // The name is the host, when nobody gives one.
        for (input, name, host) in [
            (json!({"url": " https://Example.com/moot?a=1 "}), "example.com", "example.com"),
            (json!({"url": "http://127.0.0.1:1/", "name": "The wiki"}), "The wiki", "127.0.0.1"),
        ] {
            let mut input = input;
            input["kind"] = json!("outgoing");
            let made = ben.call("webhook.create", input).await;
            let webhook = &made["webhook"];
            assert_eq!((&webhook["kind"], &webhook["name"]), (&json!("outgoing"), &json!(name)));
            assert_eq!((&webhook["host"], &webhook["channel_id"]), (&json!(host), &json!(null)));
            // The rest of an address is often a secret.
            assert!(!made.to_string().contains("://"), "{made}");
            let key = made["secret"].as_str().unwrap().strip_prefix("whsec_").unwrap();
            assert_eq!((&made["post_url"], STANDARD.decode(key).unwrap().len()), (&json!(null), 32));
        }
        assert!(events.up_to_now().await.is_empty(), "nobody is told");
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM users WHERE kind = 'bot'").await, json!([0]));
    }

    /// The handle is the name, and gives way to everybody who has it: here, on the server, and to a bot of the same name.
    #[tokio::test]
    async fn the_handle_of_its_bot() {
        let s = TestServer::start().await;
        s.outside("deploys", false).await;
        s.member("deploys-2").await;
        for (name, handle) in
            [("Deploys", "deploys-3"), ("Deploys", "deploys-4"), ("Everyone", "everyone-2"), ("デプロイ", "hook")]
        {
            let input = json!({"kind": "incoming", "name": name, "channel": "general"});
            let made = s.owner().call("webhook.create", input).await;
            let bot = s.owner().call("user.show", json!({"user": made["webhook"]["user_id"]})).await;
            assert_eq!((&bot["handle"], &bot["name"]), (&json!(handle), &json!(name)));
        }
    }

    #[tokio::test]
    async fn refused() {
        let incoming = json!({"kind": "incoming", "name": "Deploys", "channel": "general"});
        let outgoing = json!({"kind": "outgoing", "url": "http://127.0.0.1:1/"});
        refused_without_a_session("webhook.create", outgoing.clone()).await;
        hidden_from_outsiders_who_are_admins(incoming.clone()).await;
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.host("ben").await);
        for input in [&incoming, &outgoing] {
            is(ada.fails("webhook.create", input.clone()).await, 403, "Only an admin can do this.");
            // Said before anything about the input.
            let token = ben.with_token().await;
            for input in [input.clone(), json!({"kind": "incoming"})] {
                let e = token.fails("webhook.create", input).await;
                needs_another_key(e);
            }
        }

        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.create", json!({"name": "old"})).await;
        ben.call("channel.join", json!({"channel": "old"})).await;
        ada.call("channel.archive", json!({"channel": "old"})).await;
        let dm = ben.call("dm.open", json!({"users": ["ada"]})).await["id"].clone();
        let before = s.ask("SELECT json_array(count(*)) FROM events").await;
        for (channel, status, why) in [
            (json!("plans"), 403, "Join #plans first."),
            (json!("old"), 409, "#old is archived."),
            (dm, 400, "This is a direct message."),
        ] {
            let mut input = incoming.clone();
            input["channel"] = channel;
            is(ben.fails("webhook.create", input).await, status, why);
        }
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM events").await, before);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM users WHERE kind = 'bot'").await, json!([0]));

        // Of both kinds together.
        let ben = ben.keeping();
        for i in 0..50 {
            ben.call("webhook.create", if i % 2 == 0 { incoming.clone() } else { outgoing.clone() }).await;
        }
        for input in [incoming, outgoing] {
            is(ben.fails("webhook.create", input).await, 409, "There are already 50 webhooks. Delete one first.");
        }
    }

    async fn hidden_from_outsiders_who_are_admins(input: serde_json::Value) {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let secret = s.private("secret", &[ada.id]).await;
        let with = |channel| {
            let mut input = input.clone();
            input["channel"] = channel;
            input
        };
        for client in [s.admin("cleo").await, s.owner()] {
            let none = client.fails("webhook.create", with(json!(999))).await;
            assert_eq!((none.status, none.code.as_str()), (404, "not_found"));
            for channel in [json!(secret), json!("#secret")] {
                assert_eq!(client.fails("webhook.create", with(channel)).await, none);
            }
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ben = s.admin("ben").await;
        let address = "Enter an address that starts with https:// or http://.";
        for (input, field, why) in [
            (json!({"kind": "incoming", "channel": "general"}), "name", "Enter a name."),
            (json!({"kind": "incoming", "channel": "general", "name": " \u{200b}"}), "name", "Enter a name."),
            (json!({"kind": "incoming", "name": "x"}), "channel", "Pick a channel."),
            (
                json!({"kind": "incoming", "name": "x", "channel": "general", "url": "https://example.com"}),
                "url",
                "Only an outgoing webhook takes an address.",
            ),
            (
                json!({"kind": "outgoing", "url": "https://example.com", "channel": "general"}),
                "channel",
                "Only an incoming webhook has a channel.",
            ),
            (json!({"kind": "outgoing"}), "url", "Enter an address."),
            (json!({"kind": "outgoing", "url": " "}), "url", "Enter an address."),
            (json!({"kind": "outgoing", "url": "example.com/x"}), "url", address),
            (json!({"kind": "outgoing", "url": "https://"}), "url", address),
            (json!({"kind": "outgoing", "url": "file:///etc/passwd"}), "url", address),
            (json!({"kind": "outgoing", "url": "javascript:alert(1)"}), "url", address),
            (
                json!({"kind": "outgoing", "url": format!("https://example.com/{}", "x".repeat(2000))}),
                "url",
                "Use at most 2000 characters.",
            ),
        ] {
            let e = ben.fails("webhook.create", input.clone()).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some(field)), "{input}");
        }
        for wrong in [nothing(), json!({"kind": "both"}), json!({"kind": "incoming", "name": "x".repeat(81)})] {
            assert_eq!(ben.fails("webhook.create", wrong).await.code, "invalid");
        }
        no_such_channel_for_one().await;
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM webhooks").await, json!([0]));
    }

    async fn no_such_channel_for_one() {
        let s = TestServer::start().await;
        for channel in [json!(0), json!(999), json!("gener"), json!("")] {
            let input = json!({"kind": "incoming", "name": "x", "channel": channel});
            let none = "This conversation doesn’t exist, or you’re not in it.";
            is(s.owner().fails("webhook.create", input).await, 404, none);
        }
    }
}

mod list {
    use serde_json::json;

    use crate::ops::{is, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ben, cleo) = (s.host("ben").await, s.admin("cleo").await);
        let empty = json!({"items": [], "count": 0, "limit": 50, "truncated": false, "next_cursor": null});
        assert_eq!(ben.call("webhook.list", nothing()).await, empty);
        let secret = s.private("secret", &[ben.id]).await;
        let mut made = Vec::new();
        for input in [
            json!({"kind": "incoming", "name": "Deploys", "channel": secret}),
            json!({"kind": "outgoing", "url": "http://127.0.0.1:1/"}),
        ] {
            made.push(ben.call("webhook.create", input).await);
        }
        // Every admin sees all of them. Never what they are used with, and of a private channel the id alone.
        for client in [&ben, &cleo] {
            let list = client.call("webhook.list", nothing()).await;
            assert_eq!(list["items"], json!([made[0]["webhook"], made[1]["webhook"]]));
            let text = list.to_string();
            let token = made[0]["post_url"].as_str().unwrap().rsplit('/').next().unwrap();
            assert!(!text.contains(token) && !text.contains(made[1]["secret"].as_str().unwrap()));
            assert!(!text.contains("\"secret\""), "{text}");
        }
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("webhook.list", nothing()).await;
        let s = TestServer::start().await;
        for client in [s.member("ada").await, s.bot("bot").await] {
            is(client.fails("webhook.list", nothing()).await, 403, "Only an admin can do this.");
        }
    }
}

mod delete {
    use moot_server::store;
    use serde_json::json;

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.host("ben").await);
        let input = json!({"kind": "incoming", "name": "Deploys", "channel": "general"});
        let hook = ben.call("webhook.create", input).await["webhook"].clone();
        let bot = hook["user_id"].clone();
        ada.call("channel.create", json!({"name": "plans"})).await;
        ada.call("channel.add_member", json!({"channel": "plans", "user": bot})).await;
        let dm = ada.call("dm.open", json!({"users": [bot]})).await["id"].clone();
        let mut events = ada.events().await;

        // Another admin can do it too.
        let cleo = s.admin("cleo").await;
        assert_eq!(cleo.call("webhook.delete", json!({"webhook_id": hook["id"]})).await, nothing());
        let heard = events.up_to_now().await;
        assert_eq!(types(&heard), ["user.deactivated"]);
        let user = &heard[0]["data"]["user"];
        assert_eq!((&user["id"], &user["deactivated_at"]), (&bot, &json!(s.clock().now().0)));
        assert_eq!(ben.call("webhook.list", nothing()).await["count"], 0);
        let channels =
            "SELECT json_group_array(channel_id) FROM members JOIN users u ON u.id = user_id WHERE u.kind = 'bot'";
        assert_eq!(s.ask(channels).await, json!([dm]), "in a direct message the people never change");

        // An outgoing one has no bot, and nobody hears of it.
        let made = ben.call("webhook.create", json!({"kind": "outgoing", "url": "http://127.0.0.1:1/"})).await;
        ben.call("webhook.delete", json!({"webhook_id": made["webhook"]["id"]})).await;
        assert!(events.up_to_now().await.is_empty());
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM webhooks").await, json!([0]));
    }

    #[tokio::test]
    async fn a_native_webhook_id_keeps_all_its_bits() {
        let s = TestServer::start().await;
        let owner = s.owner();
        let input = json!({"kind": "incoming", "name": "Deploys", "channel": "general"});
        owner.call("webhook.create", input).await;
        let id = (1_i64 << 53) + 1;
        s.app
            .store
            .write(move |tx, _| {
                tx.execute("UPDATE webhooks SET id = ?1 WHERE id = 1", [id])?;
                Ok(())
            })
            .await
            .unwrap();
        let input = json!({"webhook_id": id});
        assert_eq!(owner.asks("webhook.delete", input.clone()).await["input"], input);
        assert_eq!(owner.call("webhook.delete", input).await, nothing());
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("webhook.delete", json!({"webhook_id": 1})).await;
        let s = TestServer::start().await;
        let ben = s.host("ben").await;
        ben.call("webhook.create", json!({"kind": "outgoing", "url": "http://127.0.0.1:1/"})).await;
        for client in [s.member("ada").await, s.bot("bot").await] {
            is(client.fails("webhook.delete", json!({"webhook_id": 1})).await, 403, "Only an admin can do this.");
        }
        is(ben.fails("webhook.delete", json!({"webhook_id": 2})).await, 404, "That webhook doesn’t exist.");
        assert_eq!(ben.call("webhook.list", nothing()).await["count"], 1);

        // Its bot was thrown out already: nothing more to tell.
        let input = json!({"kind": "incoming", "name": "Deploys", "channel": "general"});
        let hook = ben.call("webhook.create", input).await["webhook"].clone();
        let (bot, now) = (hook["user_id"].as_i64().unwrap(), s.clock().now());
        s.app.store.write(move |tx, _| store::deactivate(tx, bot, now)).await.unwrap();
        let mut events = ben.events().await;
        ben.call("webhook.delete", json!({"webhook_id": hook["id"]})).await;
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for wrong in [nothing(), json!({"webhook_id": "x"}), json!({"webhook_id": 1, "x": 1})] {
            assert_eq!(s.owner().fails("webhook.delete", wrong).await.code, "invalid");
        }
    }
}
