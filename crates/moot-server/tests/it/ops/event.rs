mod list {
    use std::time::Duration;

    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::ops::{refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    /// A script that asks now and then: it starts at the newest event, and goes on from the `seq` of each answer.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let start = ada.call("event.list", nothing()).await;
        let empty = json!({"items": [], "count": 0, "limit": 100, "truncated": false, "seq": 0, "reset": false});
        assert_eq!(start, empty);

        let mut live = ada.events().await;
        for text in ["one", "two", "three"] {
            ben.call("message.send", json!({"channel": "general", "text": text})).await;
        }
        let heard = live.up_to_now().await;
        assert_eq!(types(&heard), ["message.created"; 3]);
        let page = ada.call("event.list", json!({"since": 0, "limit": 2})).await;
        assert_eq!(page["items"], json!(heard[..2]), "not what the stream sends");
        assert_eq!((&page["count"], &page["limit"], &page["truncated"]), (&json!(2), &json!(2), &json!(true)));
        assert_eq!(page["seq"], heard[1]["seq"]);
        let rest = ada.call("event.list", json!({"since": page["seq"], "limit": 2})).await;
        // `up_to_now` made the last one.
        assert_eq!((&rest["items"][0], &rest["items"][1]["type"]), (&heard[2], &json!("workspace.updated")));
        assert_eq!(
            (&rest["truncated"], &rest["reset"]),
            (&json!(false), &json!(false)),
            "a full page, and the last one"
        );
        // Without a place it says where the next one starts, and none of what was.
        let now = ada.call("event.list", nothing()).await;
        assert_eq!((&now["count"], &now["seq"]), (&json!(0), &rest["seq"]));
        assert_eq!(ada.call("event.list", json!({"since": 0, "limit": 9999})).await["limit"], 500);
    }

    /// Only what the stream would give them, and the place moves on past the rest.
    #[tokio::test]
    async fn for_others() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let secret = ada.call("channel.create", json!({"name": "secret", "kind": "private"})).await["id"].clone();
        ada.call("message.send", json!({"channel": secret, "text": "Nobody hears this"})).await;
        let newest = s.app.store.read(newest_seq).await.unwrap();
        for outsider in [&ben, &s.admin("cleo").await, &s.owner(), &s.bot("bot").await] {
            let page = outsider.call("event.list", json!({"since": 0})).await;
            assert_eq!((&page["items"], &page["seq"]), (&json!([]), &json!(newest)));
        }
        let hers = ada.call("event.list", json!({"since": 0})).await;
        let hers = hers["items"].as_array().unwrap();
        assert!(types(hers).contains(&"channel.created") && types(hers).contains(&"message.created"));
        // Whoever comes in later reads the past of the channel, and whoever left does not any more.
        ada.call("channel.add_member", json!({"channel": secret, "user": ben.id})).await;
        let page = ben.call("event.list", json!({"since": 0})).await;
        assert!(types(page["items"].as_array().unwrap()).contains(&"message.created"));
        ada.call("channel.leave", json!({"channel": secret})).await;
        let page = ada.call("event.list", json!({"since": 0})).await;
        assert!(!types(page["items"].as_array().unwrap()).contains(&"message.created"), "{page}");
    }

    /// An event goes out as it was stored: one of an older version, with fields and a type that nobody knows now, too.
    #[tokio::test]
    async fn as_stored() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let old = "INSERT INTO events (seq, at, type, payload)
                   VALUES (1, 5, 'huddle.started', '{\"huddle\": {\"id\": 3, \"old\": null}}')";
        s.app.store.write(move |tx, _| Ok(tx.execute_batch(old)?)).await.unwrap();
        let page = ada.call("event.list", json!({"since": 0})).await;
        let event = json!({"seq": 1, "type": "huddle.started", "at": 5, "data": {"huddle": {"id": 3, "old": null}}});
        assert_eq!(page["items"], json!([event]));
    }

    #[tokio::test]
    async fn reset() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for text in ["one", "two", "three"] {
            ada.call("message.send", json!({"channel": "general", "text": text})).await;
        }
        s.clock().advance(31 * Duration::from_secs(86_400));
        let s = s.restart().await;
        let newest = s.app.store.read(newest_seq).await.unwrap();
        // Too old, or later than all there is: a backup was put back.
        for since in [1, -1, i64::MIN, newest + 1, i64::MAX] {
            let page = ada.call("event.list", json!({"since": since})).await;
            let reset =
                json!({"items": [], "count": 0, "limit": 100, "truncated": false, "seq": newest, "reset": true});
            assert_eq!(page, reset, "{since}");
        }
        let page: Value = ada.call("event.list", json!({"since": newest})).await;
        assert_eq!((&page["reset"], &page["seq"]), (&json!(false), &json!(newest)));
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("event.list", nothing()).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let e = olga.fails("event.list", json!({"limit": 0})).await;
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, "limit is 1 or more.", Some("limit")));
        for (input, field) in [
            (json!({"since": "yesterday"}), "since"),
            (json!({"since": 1.5}), "since"),
            (json!({"limit": -1}), "limit"),
            (json!({"after": 1}), "after"),
        ] {
            let e = olga.fails("event.list", input).await;
            assert_eq!((e.status, e.field.as_deref()), (400, Some(field)));
        }
    }
}
