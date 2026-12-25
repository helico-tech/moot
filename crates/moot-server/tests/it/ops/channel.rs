mod members {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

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
            assert_eq!(bot.call("channel.members", json!({"channel": channel})).await, expected, "{channel}");
        }

        let page = async |cursor: &Value| {
            ada.call("channel.members", json!({"channel": "general", "limit": 2, "cursor": cursor})).await
        };
        let first = page(&Value::Null).await;
        assert_eq!((ids(&first), &first["truncated"]), (vec![1, ada.id], &json!(true)));
        let last = page(&first["next_cursor"]).await;
        assert_eq!((ids(&last), &last["truncated"], &last["next_cursor"]), (vec![ben.id], &json!(false), &json!(null)));

        // Only the people of this one, for those who are in it.
        let secret = s.private("secret", &[ben.id, bot.id]).await;
        for channel in [json!(secret), json!("secret")] {
            assert_eq!(ids(&ben.call("channel.members", json!({"channel": channel})).await), [ben.id, bot.id]);
        }
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ben = s.member("ben").await;
        let secret = s.private("secret", &[ben.id]).await;
        for client in [s.nobody(), s.gone("gus").await] {
            let e = client.fails("channel.members", json!({"channel": "general"})).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
        }
        // A private channel is not there for those who are not in it, the owner too: the same answer as for one that never was.
        for client in [s.member("ada").await, s.bot("bot").await, s.admin("cleo").await, s.owner()] {
            let none = client.fails("channel.members", json!({"channel": 999})).await;
            assert_eq!((none.status, none.code.as_str()), (404, "not_found"));
            for channel in [json!(secret), json!(secret.to_string()), json!("secret"), json!("#secret")] {
                assert_eq!(client.fails("channel.members", json!({"channel": channel})).await, none, "{channel}");
            }
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for channel in
            [json!(0), json!(999), json!("999"), json!(""), json!("#"), json!("##general"), json!("gener"), json!("%")]
        {
            let e = ada.fails("channel.members", json!({"channel": channel})).await;
            let message = "This conversation doesn’t exist, or you’re not in it.";
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "not_found", message), "{channel}");
        }
        for (input, field) in [
            // Said before anything about the channel.
            (json!({"channel": 999, "limit": 0}), Some("limit")),
            (json!({"channel": 999, "cursor": "x"}), Some("cursor")),
            (nothing(), None),
            (json!({"channel": null}), None),
            (json!({"channel": 1, "user": 1}), None),
        ] {
            let e = ada.fails("channel.members", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", field), "{input}");
        }
        assert_eq!(ada.call("channel.members", json!({"channel": 1, "limit": 1001})).await["limit"], 1000);
    }
}
