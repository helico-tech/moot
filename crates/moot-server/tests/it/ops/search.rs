//! Finding messages by their words.

mod messages {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::ops::{hidden_from_outsiders, is, refused_without_a_session};
    use crate::server::{Client, TestServer, nothing};

    /// The texts that a search finds, in their order.
    async fn found(by: &Client, input: Value) -> Vec<String> {
        let list = by.call("search.messages", input).await;
        list["items"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().into()).collect()
    }

    async fn words(by: &Client, query: &str) -> Vec<String> {
        found(by, json!({"query": query})).await
    }

    async fn say(by: &Client, channel: impl Into<Value>, text: &str) -> i64 {
        let sent = by.call("message.send", json!({"channel": channel.into(), "text": text})).await;
        sent["id"].as_i64().unwrap()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let mut events = ben.events().await;
        say(&ada, "general", "The frame is here").await;
        let last = say(&ada, "general", "Two FRAMES more, on Friday").await;
        events.up_to_now().await;

        // The newest first, and each as `message.show` gives it.
        let list = ben.call("search.messages", json!({"query": "frame"})).await;
        let shown = ben.call("message.show", json!({"message_id": last})).await;
        assert_eq!(list["items"][0], shown);
        let rest = json!([list["count"], list["limit"], list["truncated"], list["next_cursor"]]);
        assert_eq!(rest, json!([2, 20, false, null]));
        assert!(events.up_to_now().await.is_empty(), "nobody hears of a search");
        assert_eq!(words(&s.bot("bot").await, "frame").await.len(), 2);
    }

    /// contract.md, section 6, "Search queries".
    #[tokio::test]
    async fn words_and_phrases() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let texts = [
            "The deployment is on Friday",
            "Friday: deploy the rack, or not",
            "Un café près de l’École",
            "NOT a star * and NEAR(the, van)",
            "Straße 12, 會議在星期五",
            "O'Brien sent a foo-bar",
        ];
        for text in texts {
            say(&ada, "general", text).await;
        }
        for (query, finds) in [
            // A word is also the start of a longer one, and never the middle.
            ("deploy", &[1, 0][..]),
            ("deployment", &[0]),
            ("ployment", &[]),
            // Every word, in any order.
            ("friday deploy", &[1, 0]),
            ("friday café", &[]),
            // A phrase: whole words in a row.
            ("\"on friday\"", &[0]),
            ("“on friday”", &[0]),
            ("\"friday on\"", &[]),
            ("\"on fri\"", &[]),
            ("deploy \"the rack\"", &[1]),
            // A lone quote is dropped.
            ("\"friday", &[1, 0]),
            // Neither case nor accents matter, whoever wrote them.
            ("CAFE ecole", &[2]),
            ("fríday", &[1, 0]),
            // What is an operator elsewhere is a word here.
            ("deploy OR café", &[]),
            ("deploy NOT rack", &[1]),
            ("NOT", &[3, 1]),
            ("NEAR(the van)", &[3]),
            ("near(", &[3]),
            ("star *", &[3]),
            ("dep*", &[1, 0]),
            ("text:friday", &[]),
            ("^friday", &[1, 0]),
            ("-friday", &[1, 0]),
            ("o'brien", &[5]),
            ("foo-bar", &[5]),
            ("strasse", &[]),
            ("會議", &[4]),
            ("deploy\0ment", &[0]),
            // The first ten count.
            ("the the the the the the the the the the nothing", &[3, 1, 0]),
        ] {
            let finds: Vec<_> = finds.iter().map(|i: &usize| texts[*i]).collect();
            assert_eq!(words(&ada, query).await, finds, "{query}");
        }
    }

    #[tokio::test]
    async fn channel_author_and_dates() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        ada.call("channel.create", json!({"name": "plans"})).await;
        let begin = s.clock().now().0;
        say(&ada, "general", "frame 1").await;
        s.clock().advance(Duration::from_secs(60));
        say(&ada, "plans", "frame 2").await;
        s.clock().advance(Duration::from_secs(60));
        say(&ben, "general", "frame 3").await;
        for (rest, finds) in [
            (json!({}), &["frame 3", "frame 2", "frame 1"][..]),
            (json!({"channel": "#plans"}), &["frame 2"]),
            (json!({"channel": s.general}), &["frame 3", "frame 1"]),
            (json!({"author": "@ada"}), &["frame 2", "frame 1"]),
            (json!({"author": ben.id}), &["frame 3"]),
            (json!({"author": "ada", "channel": "general"}), &["frame 1"]),
            // The start is in it, the end is not.
            (json!({"from": begin + 60_000}), &["frame 3", "frame 2"]),
            (json!({"to": begin + 60_000}), &["frame 1"]),
            (json!({"from": begin + 60_000, "to": begin + 60_001}), &["frame 2"]),
            (json!({"from": begin + 1, "to": begin}), &[]),
        ] {
            let mut input = rest;
            input["query"] = json!("frame");
            assert_eq!(found(&ada, input.clone()).await, finds, "{input}");
        }
    }

    /// The page after another one goes on where it ended, whatever was written since.
    #[tokio::test]
    async fn in_pages() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for i in 0..5 {
            say(&ada, "general", &format!("frame {i}")).await;
        }
        let first = ada.call("search.messages", json!({"query": "frame", "limit": 2})).await;
        assert_eq!((&first["count"], &first["truncated"]), (&json!(2), &json!(true)));
        say(&ada, "general", "frame 5").await;
        let mut texts = Vec::new();
        let mut cursor = first["next_cursor"].clone();
        while !cursor.is_null() {
            let page = ada.call("search.messages", json!({"query": "frame", "limit": 2, "cursor": cursor})).await;
            texts.extend(page["items"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().to_string()));
            cursor = page["next_cursor"].clone();
        }
        assert_eq!(texts, ["frame 2", "frame 1", "frame 0"]);
    }

    /// What can be read is found, and nothing else.
    #[tokio::test]
    async fn only_what_one_can_read() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        // He is not in it, and it is archived. It is public, and that is enough.
        ada.call("channel.create", json!({"name": "old"})).await;
        say(&ada, "old", "frame in old").await;
        ada.call("channel.archive", json!({"channel": "old"})).await;
        let root = say(&ada, "general", "Which one?").await;
        ada.call("message.send", json!({"channel": "general", "text": "frame in a reply", "thread": root})).await;
        let secret = s.private("secret", &[ada.id]).await;
        say(&ada, secret, "frame in secret").await;
        let dm = ada.call("dm.open", json!({"users": ["olga"]})).await["id"].clone();
        say(&ada, dm, "frame between us").await;

        let open = ["frame in a reply", "frame in old"];
        assert_eq!(words(&ada, "frame").await, ["frame between us", "frame in secret", open[0], open[1]]);
        assert_eq!(words(&s.owner(), "frame").await, ["frame between us", open[0], open[1]]);
        for client in [&ben, &s.admin("cleo").await, &s.bot("bot").await] {
            assert_eq!(words(client, "frame").await, open);
            let mine = json!({"query": "frame", "author": "ada", "limit": 1});
            let list = client.call("search.messages", mine).await;
            // Nor does a page say that there was more.
            let next = json!({"query": "frame", "author": "ada", "limit": 1, "cursor": list["next_cursor"]});
            let last = client.call("search.messages", next).await;
            assert_eq!((&last["items"][0]["text"], &last["truncated"]), (&json!(open[1]), &json!(false)));
        }
        // Who comes in finds it, who leaves does not.
        ada.call("channel.add_member", json!({"channel": secret, "user": "ben"})).await;
        assert_eq!(words(&ben, "secret").await, ["frame in secret"]);
        ben.call("channel.leave", json!({"channel": secret})).await;
        assert!(words(&ben, "secret").await.is_empty());
    }

    #[tokio::test]
    async fn an_edit_and_a_delete_are_followed() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let id = say(&ada, "general", "The frame is here").await;
        ada.call("message.edit", json!({"message_id": id, "text": "The wheel is here"})).await;
        assert!(words(&ada, "frame").await.is_empty());
        assert_eq!(words(&ada, "wheel").await, ["The wheel is here"]);
        // A deleted one with replies still shows in its channel. Here it does not.
        let reply = json!({"channel": "general", "text": "Which wheel?", "thread": id});
        ada.call("message.send", reply).await;
        ada.call("message.delete", json!({"message_id": id})).await;
        assert_eq!(words(&ada, "wheel").await, ["Which wheel?"]);
        assert!(words(&ada, "here").await.is_empty());
        // The index says the same as the table.
        let check = "INSERT INTO messages_fts (messages_fts, rank) VALUES ('integrity-check', 1)";
        s.app.store.write(move |tx, _| Ok(tx.execute(check, [])?)).await.unwrap();
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("search.messages", json!({"query": "hello"})).await;
        hidden_from_outsiders("search.messages", json!({"query": "hello"})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for query in ["", " ", "\"", "*", "()", "🎉", "\0"] {
            let e = ada.fails("search.messages", json!({"query": query})).await;
            assert_eq!((e.status, e.field.as_deref()), (400, Some("query")), "{query}");
            assert_eq!(e.message, "Search for at least one letter or number.");
        }
        // Characters, not bytes.
        ada.call("search.messages", json!({"query": "é".repeat(200)})).await;
        let e = ada.fails("search.messages", json!({"query": "é".repeat(201)})).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("query")));
        assert_eq!(e.message, "Use at most 200 characters.");

        for (limit, used) in [(1, 1), (100, 100), (101, 100), (u32::MAX, 100)] {
            assert_eq!(ada.call("search.messages", json!({"query": "a", "limit": limit})).await["limit"], used);
        }
        for (key, value, field) in [
            ("limit", json!(0), Some("limit")),
            ("cursor", json!("x"), Some("cursor")),
            ("cursor", json!("0"), Some("cursor")),
            ("limit", json!(-1), None),
            ("query", json!(1), None),
            ("sort", json!("oldest"), None),
        ] {
            let mut input = json!({"query": "a"});
            input[key] = value;
            let e = ada.fails("search.messages", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", field), "{input}");
        }
        assert_eq!(ada.fails("search.messages", nothing()).await.status, 400);
        let nobody = ada.fails("search.messages", json!({"query": "a", "author": "nobody"})).await;
        is(nobody, 404, "That person doesn’t exist.");
    }
}
