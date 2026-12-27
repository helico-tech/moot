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
        crate::ops::refused_without_a_session("user.list", nothing()).await;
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
        // The same for somebody who is not there.
        for user in ["olga", "nobody"] {
            crate::ops::refused_without_a_session("user.show", json!({"user": user})).await;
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

mod create_bot {
    use std::time::Duration;

    use moot_server::store;
    use serde_json::{Value, json};

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    fn bot(handle: &str, name: &str) -> Value {
        json!({"handle": handle, "name": name})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
        let mut hers = ada.events().await;
        let made = ben.call("user.create_bot", bot(" @Stock-Bot ", "  Stock   bot ")).await;
        let user = json!({
            "id": made["id"], "kind": "bot", "handle": "stock-bot", "name": "Stock bot", "role": "member", "status": "",
            "avatar_url": null, "created_at": s.clock().now().0, "deactivated_at": null,
        });
        assert_eq!(made, user);
        let told = hers.up_to_now().await;
        assert_eq!((types(&told), &told[0]["data"]["user"]), (vec!["user.created"], &made));
        // An admin's token can do it too.
        s.owner().with_token().await.call("user.create_bot", bot("other", "Other")).await;

        // It is in no channel, has no account, and no token until somebody makes one.
        assert_eq!(s.ask("SELECT json(count(*)) FROM members WHERE user_id > 3").await, 0);
        assert_eq!(s.ask("SELECT json(count(*)) FROM users WHERE kind = 'bot' AND account IS NULL").await, 2);
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 3);
        assert_eq!(ben.call("token.list", json!({"user": "stock-bot"})).await["count"], 0);

        // Then it is one like the others: it joins a public channel by itself, and people add it to a private one.
        let program = s.user(made["id"].as_i64().unwrap()).await;
        let boot = program.call("client.boot", nothing()).await;
        assert_eq!((&boot["me"]["user"], &boot["channels"]), (&made, &json!([])));
        program.call("channel.join", json!({"channel": "general"})).await;
        let said = program.call("message.send", json!({"channel": "general", "text": "12 left"})).await;
        assert_eq!(said["user_id"], made["id"]);
        ada.call("channel.create", json!({"name": "money", "kind": "private"})).await;
        ada.call("channel.add_member", json!({"channel": "money", "user": "stock-bot"})).await;
        program.call("message.send", json!({"channel": "money", "text": "Here too"})).await;
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("user.create_bot", bot("stock", "Stock")).await;
        let s = TestServer::start().await;
        for client in [s.member("ada").await, s.bot("bot").await] {
            is(client.fails("user.create_bot", bot("stock", "Stock")).await, 403, "Only an admin can do this.");
        }
    }

    /// Of somebody here, of a bot, of who is out, and of who has an account and is not here.
    #[tokio::test]
    async fn a_handle_that_somebody_has() {
        let s = TestServer::start().await;
        let (olga, _, _) = (s.owner(), s.bot("bot").await, s.gone("gus").await);
        s.workspace("other").await.member("dora").await;
        s.outside("eli", false).await;
        let mut events = olga.events().await;
        for handle in ["olga", "bot", "gus", "dora", "eli", "@Eli"] {
            let e = olga.fails("user.create_bot", bot(handle, "Stock")).await;
            let got = (e.status, e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (409, "That handle is taken.", Some("handle")), "{handle}");
        }
        // A bot of another workspace is nobody here.
        olga.call("user.create_bot", bot("stock", "Stock")).await;
        s.workspace("third").await.owner().call("user.create_bot", bot("stock", "Stock")).await;
        assert_eq!(types(&events.up_to_now().await), ["user.created"]);
    }

    /// Whoever gives an account its handle holds the turn: the bot is made after it, and not between its two steps.
    #[tokio::test]
    async fn waits_for_a_handle_that_is_on_its_way() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let turn = s.server.turn.clone().lock_owned().await;
        let olga = s.owner();
        let asked = tokio::spawn(async move { olga.fails("user.create_bot", bot("stock", "Stock")).await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!asked.is_finished(), "it did not wait");
        s.server.accounts.write(move |tx, _| store::set_handle(tx, ada.account, "stock")).await.unwrap();
        drop(turn);
        assert_eq!(asked.await.unwrap().status, 409);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for (input, message, field) in [
            (bot("", "Stock"), "Enter a handle.", "handle"),
            (bot("stock bot", "Stock"), "Use letters, numbers, dots, dashes and underscores.", "handle"),
            (bot("2nd", "Stock"), "Start with a letter, and end with a letter or a number.", "handle"),
            (bot("channel", "Stock"), "That handle is taken.", "handle"),
            (bot("stock", " \u{200b}"), "Enter a name.", "name"),
        ] {
            let e = s.owner().fails("user.create_bot", input).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some(field)));
        }
        let long = "x".repeat(81);
        for wrong in [nothing(), json!({"handle": "stock"}), bot("stock", &long), json!({"handle": 1, "name": "x"})] {
            assert_eq!(s.owner().fails("user.create_bot", wrong).await.code, "invalid");
        }
        assert_eq!(s.ask("SELECT json(count(*)) FROM users").await, 1);
    }
}
