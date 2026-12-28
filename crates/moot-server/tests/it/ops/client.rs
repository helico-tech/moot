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
        assert_eq!(
            boot["workspace"],
            json!({
                "id": s.app.id, "address": "test", "name": "Test", "general_channel_id": s.general,
                "created_at": boot["workspace"]["created_at"],
            })
        );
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
            [json!(["general", null, 2, "default", 0]), json!(["plans", 5, 1, "none", 7])]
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
        crate::ops::refused_without_a_session("client.boot", nothing()).await;
    }
}

mod report {
    use std::time::Duration;

    use moot_api::May;
    use serde_json::json;

    use crate::samples::sample;
    use crate::server::{Options, TestServer, nothing};

    const REPORT: &str = "client.report";

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let account = s.outside("ada", false).await;
        for input in [
            sample(REPORT),
            json!({"kind":"asset", "page":"/settings/profile", "error":"other", "version":"older"}),
            json!({"kind":"uncaught", "page":"/server/people", "error":"unknown", "version":"this", "location":"/assets/index-example1.js:1:2"}),
            json!({"kind":"answer", "page":"/", "error":"SyntaxError", "version":"this", "request":"7k2m9xqd"}),
        ] {
            assert_eq!(account.call(REPORT, input).await, nothing());
        }
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        assert_eq!(s.nobody().fails(REPORT, sample(REPORT)).await.status, 401);
        let token = s.owner().with_server_token(May::Manage).await;
        assert_eq!(token.fails(REPORT, sample(REPORT)).await.status, 403);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for (field, wrong) in [
            ("kind", "secret"),
            ("version", "1.2.3"),
            ("page", "/c/42"),
            ("message", "secret"),
            ("build", "/assets/index-example1.js?secret"),
            ("build", "/assets/index-../../me.js"),
            ("location", "/assets/secret.js:1:2"),
            ("location", "/assets/index-example1.js:1:secret"),
            ("location", "/assets/index-example1.js:-1:2"),
            ("request", "7k2m9xqd"),
        ] {
            let mut input = sample(REPORT);
            input[field] = json!(wrong);
            let e = s.owner().fails(REPORT, input).await;
            assert_eq!((e.status, e.field.as_deref()), (400, Some(field)));
        }
        let mut input = sample(REPORT);
        input["build"] = json!("/assets/index-example1.js");
        input["location"] = json!("/assets/secret.js:1:2");
        assert_eq!(s.owner().fails(REPORT, input).await.field.as_deref(), Some("location"));
        let input = json!({"kind":"answer", "page":"/", "error":"SyntaxError", "version":"this", "request":"bad-id"});
        assert_eq!(s.owner().fails(REPORT, input).await.status, 400);
    }

    #[tokio::test]
    async fn twenty_in_any_hour_across_all_sessions() {
        let s = TestServer::with(Options { limits: true, ..Default::default() }).await;
        let (one, two) = (s.owner(), s.owner().with_session().await);
        one.call(REPORT, sample(REPORT)).await;
        s.clock().advance(Duration::from_secs(1800));
        for _ in 1..20 {
            two.call(REPORT, sample(REPORT)).await;
        }
        let e = one.fails(REPORT, sample(REPORT)).await;
        assert_eq!((e.status, e.retry_after), (429, Some(1800)));
        s.member("ada").await.call(REPORT, sample(REPORT)).await;
        s.clock().advance(Duration::from_secs(1799));
        assert_eq!(two.fails(REPORT, sample(REPORT)).await.retry_after, Some(1));
        s.clock().advance(Duration::from_secs(1));
        two.call(REPORT, sample(REPORT)).await;
        assert_eq!(one.fails(REPORT, sample(REPORT)).await.retry_after, Some(1800));
    }
}
