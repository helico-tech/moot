mod list {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::server::{TestServer, nothing};

    fn handles(list: &Value) -> Vec<&str> {
        list["items"].as_array().unwrap().iter().map(|user| user["handle"].as_str().unwrap()).collect()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        // The bot is in no channel, and Ben alone in one that the others do not know.
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        s.private("secret", &[ben.id]).await;
        let (bot, gone) = (s.bot("bot").await, s.gone("gus").await);

        let all = ada.call("user.list", nothing()).await;
        assert_eq!(handles(&all), ["olga", "ada", "ben", "bot", "gus"]);
        assert_eq!(
            (&all["count"], &all["limit"], &all["truncated"], &all["next_cursor"]),
            (&json!(5), &json!(200), &json!(false), &json!(null))
        );
        assert_eq!(all["items"], ada.call("client.boot", nothing()).await["users"]);
        assert_eq!((&all["items"][3]["kind"], all["items"][3]["id"].as_i64()), (&json!("bot"), Some(bot.id)));
        assert_eq!((&all["items"][4]["deactivated_at"], gone.id), (&json!(s.clock().now()), 5));
        assert_eq!(bot.call("user.list", nothing()).await, all);

        // In pages, while somebody new comes: nobody twice, and nobody left out.
        let first = ada.call("user.list", json!({"limit": 2})).await;
        assert_eq!(
            (handles(&first), &first["count"], &first["truncated"]),
            (vec!["olga", "ada"], &json!(2), &json!(true))
        );
        s.member("eve").await;
        let next = ada.call("user.list", json!({"limit": 2, "cursor": first["next_cursor"]})).await;
        assert_eq!((handles(&next), &next["truncated"]), (vec!["ben", "bot"], &json!(true)));
        let last = ada.call("user.list", json!({"limit": 2, "cursor": next["next_cursor"]})).await;
        // A page that is just full is the last one too.
        assert_eq!(
            (handles(&last), &last["truncated"], &last["next_cursor"]),
            (vec!["gus", "eve"], &json!(false), &json!(null))
        );
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.nobody(), s.gone("gus").await] {
            let e = client.fails("user.list", nothing()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (limit, used) in [(1, 1), (1000, 1000), (1001, 1000), (u32::MAX, 1000)] {
            assert_eq!(ada.call("user.list", json!({"limit": limit})).await["limit"], used);
        }
        for (input, field) in [
            (json!({"limit": 0}), Some("limit")),
            (json!({"cursor": ""}), Some("cursor")),
            (json!({"cursor": "olga"}), Some("cursor")),
            (json!({"cursor": "-1"}), Some("cursor")),
            (json!({"limit": -1}), None),
            (json!({"limit": "2"}), None),
            (json!({"role": "admin"}), None),
        ] {
            let e = ada.fails("user.list", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", field), "{input}");
        }
    }
}

mod show {
    use serde_json::{Value, json};

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, bot, gone) = (s.member("ada").await, s.bot("bot").await, s.gone("gus").await);
        let boot = ada.call("client.boot", nothing()).await;
        // An id, digits, a handle, and as one writes it in a message.
        for user in [json!(ada.id), json!(ada.id.to_string()), json!("ada"), json!("@ada"), json!(" @Ada ")] {
            assert_eq!(bot.call("user.show", json!({"user": user})).await, boot["me"]["user"], "{user}");
        }
        // Everybody, also who is in no channel or gone.
        for (id, at) in [(bot.id, 2), (gone.id, 3)] {
            assert_eq!(ada.call("user.show", json!({"user": id})).await, boot["users"][at]);
        }
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.nobody(), s.gone("gus").await] {
            // The same for somebody who is not there.
            for user in ["olga", "nobody"] {
                let e = client.fails("user.show", json!({"user": user})).await;
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
            }
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for user in [
            json!(0),
            json!(-1),
            json!(999),
            json!("999"),
            json!(""),
            json!("@"),
            json!("ad"),
            json!("a%"),
            json!("9".repeat(40)),
        ] {
            let e = ada.fails("user.show", json!({"user": user})).await;
            assert_eq!(
                (e.status, e.code.as_str(), e.message.as_str()),
                (404, "not_found", "That person doesn’t exist."),
                "{user}"
            );
        }
        let wrong = |user: Value| json!({"user": user});
        for input in
            [nothing(), wrong(json!(null)), wrong(json!(1.5)), wrong(json!(["ada"])), json!({"user": 1, "x": 1})]
        {
            let e = ada.fails("user.show", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None), "{input}");
        }
    }
}
