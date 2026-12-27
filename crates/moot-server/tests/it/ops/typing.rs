mod start {
    use serde_json::json;

    use crate::ops::{hidden_from_outsiders, is, no_such_channel, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, eve) = (s.member("ada").await, s.member("ben").await, s.member("eve").await);
        let secret = s.private("secret", &[ada.id, ben.id]).await;
        let (mut hers, mut tab) = (ada.events().await, ada.with_session().await.events().await);
        let (mut his, mut other) = (ben.events().await, eve.events().await);

        // Those in it hear it, and not who types: in no tab of theirs.
        assert_eq!(ada.call("typing.start", json!({"channel": "#secret"})).await, nothing());
        let data = json!({"channel_id": secret, "user_id": ada.id});
        let typing = json!({"type": "typing", "at": s.clock().now(), "data": data});
        assert_eq!(his.up_to_now().await, [typing]);
        for stream in [&mut hers, &mut tab, &mut other] {
            assert_eq!(json!(stream.up_to_now().await), json!([]));
        }
        // It is stored nowhere: who comes later does not hear it.
        let missed = ben.events_since(0).await.until(|e| e["type"] == "ping").await;
        assert!(missed.iter().all(|e| e["type"] != "typing"), "{missed:?}");

        // A bot can too, where it is.
        let bot = s.bot("bot").await;
        ben.call("channel.add_member", json!({"channel": s.general, "user": bot.id})).await;
        his.up_to_now().await;
        bot.call("typing.start", json!({"channel": s.general})).await;
        assert_eq!(his.up_to_now().await[0]["data"], json!({"channel_id": s.general, "user_id": bot.id}));
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("typing.start", json!({"channel": "general"})).await;
        hidden_from_outsiders("typing.start", json!({})).await;

        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let mut events = ada.events().await;
        is(ben.fails("typing.start", json!({"channel": "plans"})).await, 403, "Join #plans first.");
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        is(ada.fails("typing.start", json!({"channel": "plans"})).await, 409, "#plans is archived.");
        assert!(events.up_to_now().await.iter().all(|e| e["type"] != "typing"));
    }

    #[tokio::test]
    async fn bad_input() {
        no_such_channel("typing.start", json!({})).await;
    }
}
