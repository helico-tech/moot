mod set {
    use std::time::Duration;

    use moot_api::May;
    use moot_server::events::Times;
    use serde_json::{Value, json};

    use crate::ops::{is, needs_another_key, refused_without_a_session};
    use crate::server::{Client, Events, Options, TestServer, nothing};

    const PING: Duration = Duration::from_millis(50);
    const MINUTE: Duration = Duration::from_secs(60);

    /// The next list of who is there.
    async fn there(events: &mut Events) -> Value {
        events.next("presence").await["data"]["active_user_ids"].take()
    }

    async fn at_boot(client: &Client) -> Value {
        client.call("client.boot", nothing()).await["active_user_ids"].take()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut events = ben.events().await;
        let (active, away) = (json!({"state": "active"}), json!({"state": "away"}));

        // Without a stream nobody is there, whatever they say; with one they are.
        assert_eq!(ada.call("presence.set", active.clone()).await, nothing());
        assert_eq!((events.up_to_now().await, at_boot(&ben).await), (vec![], json!([])));
        let mut hers = ada.events().await;
        assert_eq!((there(&mut events).await, at_boot(&ben).await), (json!([ada.id]), json!([ada.id])));
        // The whole list, each time that it changes and only then. Her own streams hear it too.
        ben.call("presence.set", active.clone()).await;
        ben.call("presence.set", active.clone()).await;
        let both = json!([ada.id, ben.id]);
        assert_eq!(there(&mut hers).await, both);
        let heard = events.up_to_now().await;
        let presence = json!({"type": "presence", "at": s.clock().now(), "data": {"active_user_ids": both}});
        assert_eq!(heard, [presence]);

        // At once, though another tab of hers is there.
        let _tab = ada.with_session().await.events().await;
        ada.call("presence.set", away.clone()).await;
        assert_eq!((there(&mut events).await, at_boot(&ada).await), (json!([ben.id]), json!([ben.id])));
        ada.call("presence.set", away).await;
        assert_eq!(events.up_to_now().await, [] as [Value; 0]);
        let stored = s.ask("SELECT json_group_array(DISTINCT type) FROM events").await;
        assert_eq!(stored, json!(["workspace.updated"]));

        // After a restart everyone is away until their client speaks.
        let s = s.restart().await;
        assert_eq!(at_boot(&ben).await, json!([]));
        drop(s);
    }

    #[tokio::test]
    async fn ends_ten_minutes_after_the_last_word() {
        let times = Times { ping: PING, ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let (_hers, mut his) = (ada.events().await, ben.events().await);
        ada.call("presence.set", json!({"state": "active"})).await;
        assert_eq!(there(&mut his).await, json!([ada.id]));
        s.clock().advance(9 * MINUTE);
        ada.call("presence.set", json!({"state": "active"})).await;
        s.clock().advance(10 * MINUTE - Duration::from_millis(1));
        assert_eq!(at_boot(&ben).await, json!([ada.id]));
        // Nobody says anything: a ping looks.
        s.clock().advance(Duration::from_millis(1));
        assert_eq!(there(&mut his).await, json!([]));
        assert_eq!(at_boot(&ben).await, json!([]));
    }

    #[tokio::test]
    async fn ends_a_while_after_the_last_stream() {
        let leave = Duration::from_millis(300);
        let times = Times { leave, ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut his = ben.events().await;
        let (mut first, mut second) = (ada.events().await, ada.events().await);
        ada.call("presence.set", json!({"state": "active"})).await;
        assert_eq!(there(&mut his).await, json!([ada.id]));

        first.leave().await;
        assert!(!first.broke().await);
        tokio::time::sleep(leave * 2).await;
        assert_eq!(his.up_to_now().await, [] as [Value; 0], "she has another one");
        // A reload.
        second.leave().await;
        assert!(!second.broke().await);
        assert_eq!(at_boot(&ben).await, json!([ada.id]), "whoever asks in between sees it");
        let mut third = ada.events().await;
        tokio::time::sleep(leave * 2).await;
        assert_eq!(his.up_to_now().await, [] as [Value; 0], "a reload shows");
        third.leave().await;
        assert_eq!(there(&mut his).await, json!([]));
    }

    #[tokio::test]
    async fn refused() {
        let input = json!({"state": "active"});
        refused_without_a_session("presence.set", input.clone()).await;
        let s = TestServer::start().await;
        let bot = s.bot("bot").await;
        let mut events = bot.events().await;
        is(bot.fails("presence.set", input).await, 403, "Only a person can do this.");
        assert_eq!((events.up_to_now().await, at_boot(&bot).await), (vec![], json!([])));

        // With a token that may only read nobody makes its person active, or away: that would keep their phone silent.
        let ada = s.member("ada").await;
        let reads = ada.with_token_that(May::Read).await;
        let _hers = reads.events().await;
        for state in ["active", "away"] {
            needs_another_key(reads.fails("presence.set", json!({"state": state})).await);
        }
        assert_eq!(at_boot(&bot).await, json!([]));
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        for input in [
            json!({}),
            json!({"state": null}),
            json!({"state": "Active"}),
            json!({"state": "busy"}),
            json!({"state": true}),
            json!({"state": "active", "user": 1}),
        ] {
            let e = ada.fails("presence.set", input.clone()).await;
            assert_eq!((e.status, e.code.as_str()), (400, "invalid"), "{input}");
        }
        assert_eq!(events.up_to_now().await, [] as [Value; 0]);
    }
}
