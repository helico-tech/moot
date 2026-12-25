mod boot {
    use moot_api::ChannelKind;
    use moot_server::store::{self, newest_seq};
    use serde_json::{Value, json};

    use crate::events::tell;
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, bot, gone) = (s.member("ada").await, s.bot("bot").await, s.gone("gus").await);
        let (id, now) = (ada.id, s.clock().now());
        let other = s.app.store.write(move |tx, _| {
            let secret = store::add_channel(tx, ChannelKind::Private, "secret", "", 1, now)?;
            store::add_member(tx, secret, 1, now)?;
            let plans = store::add_channel(tx, ChannelKind::Private, "plans", "", id, now)?;
            store::add_member(tx, plans, id, now)?;
            tx.execute("UPDATE channels SET archived_at = 5 WHERE id = ?1", [plans])?;
            tx.execute("UPDATE members SET notify = 'none', last_read_id = 7 WHERE channel_id = ?1", [plans])?;
            tx.execute("UPDATE users SET notify = 'all', status = 'At sea' WHERE id = ?1", [id])?;
            store::add_channel(tx, ChannelKind::Public, "not-joined", "", 1, now)
        });
        other.await.unwrap();
        tell(&s, "an event").await;

        let boot = ada.call("client.boot", nothing()).await;
        assert_eq!((&boot["me"]["notify"], &boot["me"]["user"]["status"]), (&json!("all"), &json!("At sea")));
        assert_eq!((&boot["workspace"]["name"], &boot["workspace"]["general_id"]), (&json!("Test"), &json!(s.general)));
        let users = boot["users"].as_array().unwrap();
        let handles: Vec<_> = users.iter().map(|user| user["handle"].as_str().unwrap()).collect();
        assert_eq!(handles, ["olga", "ada", "bot", "gus"]);
        assert_eq!(
            (&users[1], &users[2]["kind"], &users[3]["deactivated_at"]),
            (&boot["me"]["user"], &json!("bot"), &json!(now))
        );

        // Hers only, the archived one too, each with her own place in it. Whoever is deactivated is not counted.
        let channels = boot["channels"].as_array().unwrap();
        let of = |channel: &Value| {
            json!([
                channel["name"],
                channel["archived_at"],
                channel["member_count"],
                channel["me"]["notify"],
                channel["me"]["last_read_id"]
            ])
        };
        assert_eq!(
            channels.iter().map(of).collect::<Vec<_>>(),
            [json!(["general", null, 2, null, 0]), json!(["plans", 5, 1, "none", 7])]
        );
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            (&boot["seq"], &boot["version"], &boot["active_user_ids"]),
            (&json!(1), &json!(version), &json!([]))
        );
        assert_eq!((&boot["max_message"], &boot["max_upload"]), (&json!(8000), &json!(50_000_000)));

        assert_eq!(bot.call("client.boot", nothing()).await["channels"], json!([]));
        assert_eq!(gone.id, 4);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 1, "a query writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.nobody(), s.gone("gus").await] {
            let e = client.fails("client.boot", nothing()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
        }
    }
}
