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

mod update {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::ops::{refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let elsewhere = s.workspace("elsewhere").await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let there = elsewhere.member("ada").await;
        let (mut hers, mut his, mut others) = (ada.events().await, ben.events().await, there.events().await);
        let name_there = there.call("client.boot", nothing()).await["me"]["user"]["name"].clone();

        let picture = ada.upload("me.png", "image/png", b"\x89PNG\r\n\x1a\n").await;
        let input = json!({"name": " Ada  Lovelace ", "status": "At the\nworkshop", "avatar": picture});
        let me = ada.call("user.update", input).await;
        let mut expected = ada.call("client.boot", nothing()).await["me"].clone();
        assert_eq!(me, expected);
        assert_eq!(
            [&me["user"]["name"], &me["user"]["status"], &me["user"]["avatar_url"], &me["notify"]],
            [
                &json!("Ada Lovelace"),
                &json!("At the workshop"),
                &json!(format!("/files/{picture}/me.png")),
                &json!("mentions")
            ]
        );
        for events in [&mut hers, &mut his] {
            let told = events.up_to_now().await;
            assert_eq!((types(&told), &told[0]["data"]), (vec!["user.updated"], &json!({"user": me["user"]})));
        }

        // In this workspace only. It is the name that she starts with in the next one.
        assert_eq!(there.call("client.boot", nothing()).await["me"]["user"]["name"], name_there);
        assert!(others.up_to_now().await.is_empty());
        assert_eq!(ada.call("account.show", nothing()).await["account"]["name"], "Ada Lovelace");

        // What she hears of is nobody else's business.
        let me = ada.call("user.update", json!({"notify": "all"})).await;
        expected["notify"] = json!("all");
        assert_eq!(me, expected);
        let told = hers.up_to_now().await;
        let data = json!({"notify": "all", "membership": null});
        assert_eq!((types(&told), &told[0]["data"]), (vec!["notify.updated"], &data));
        assert!(his.up_to_now().await.is_empty());

        // Both at once, with a token, and by a name for herself.
        let input = json!({"user": "@ada", "status": "", "notify": "none"});
        let me = ada.with_token().await.call("user.update", input).await;
        assert_eq!((&me["user"]["status"], &me["notify"]), (&json!(""), &json!("none")));
        assert_eq!(types(&hers.up_to_now().await), ["user.updated", "notify.updated"]);
        assert_eq!(types(&his.up_to_now().await), ["user.updated"]);

        // Nothing changes.
        for input in [nothing(), json!({"name": "Ada Lovelace", "status": " ", "notify": "none"})] {
            assert_eq!(ada.call("user.update", input).await, me);
        }
        assert!(hers.up_to_now().await.is_empty() && his.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn works_for_a_bot() {
        let s = TestServer::start().await;
        let (ada, bot) = (s.member("ada").await, s.bot("bot").await);
        let mut events = ada.events().await;
        // An admin, and the bot itself.
        for (client, handle) in [(s.admin("cleo").await, "builds"), (s.owner(), "deploys"), (bot.clone(), "bot")] {
            let input = json!({"user": bot.id, "handle": format!("@{handle}"), "name": "Build bot"});
            let me = client.call("user.update", input).await;
            assert_eq!([&me["user"]["id"], &me["user"]["handle"]], [&json!(bot.id), &json!(handle)]);
            let told = events.next("user.updated").await;
            assert_eq!(told["data"]["user"], me["user"]);
        }
        let own = bot.call("user.update", json!({"status": "Resting"})).await;
        assert_eq!((&own["user"]["id"], &own["user"]["status"]), (&json!(bot.id), &json!("Resting")));
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts WHERE name = 'Build bot'").await, 0);
    }

    /// Between the look at the accounts and the write in the workspace no account can change: else a bot could get the handle that
    /// somebody has just taken, and of two new names an older one could be the last in the account.
    #[tokio::test]
    async fn the_accounts_stand_still_meanwhile() {
        let s = TestServer::start().await;
        let (ada, eve, bot) = (s.member("ada").await, s.outside("eve", false).await, s.bot("bot").await);
        for (i, (client, input)) in
            [(s.owner(), json!({"user": bot.id, "handle": "builds"})), (ada, json!({"name": "Ada L"}))]
                .into_iter()
                .enumerate()
        {
            // The workspace is busy, so that the write waits.
            let (held, holds) = tokio::sync::oneshot::channel();
            let (go, wait) = std::sync::mpsc::channel::<()>();
            let store = s.app.store.clone();
            let hold = move || {
                let _ = held.send(());
                let _ = wait.recv();
                Ok(())
            };
            let busy = tokio::spawn(async move { store.write(move |_, _| hold()).await });
            holds.await.unwrap();
            let first = tokio::spawn(async move { client.call("user.update", input).await });
            tokio::time::sleep(Duration::from_millis(100)).await;
            let (her, handle) = (eve.clone(), format!("eve-{i}"));
            let next = tokio::spawn(async move { her.call("account.update", json!({"handle": handle})).await });
            tokio::time::sleep(Duration::from_millis(100)).await;
            let taken = ["eve-0", "eve-1"][i];
            let has_it = async || {
                let all = s.ask_server("SELECT json_group_array(handle) FROM accounts").await;
                all.as_array().unwrap().contains(&json!(taken))
            };
            assert!(!has_it().await, "it did not wait for its turn");
            go.send(()).unwrap();
            busy.await.unwrap().unwrap();
            first.await.unwrap();
            next.await.unwrap();
            assert!(has_it().await);
        }
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("user.update", json!({"status": "Here"})).await;
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
        let mut events = ben.events().await;
        // Nobody changes another person, whoever they are, and only an admin a bot.
        let people = "Only they can change this.";
        for (client, whom, message) in [
            (&ada, ben.id, people),
            (&s.admin("cleo").await, ben.id, people),
            (&s.owner(), ben.id, people),
            (&bot, ben.id, people),
            (&ada, bot.id, "Only an admin can do this."),
            (&s.bot("other").await, bot.id, "Only an admin can do this."),
        ] {
            for input in [json!({"status": "Mine"}), json!({"handle": "mine"}), json!({"notify": "none"}), nothing()] {
                let mut input = input;
                input["user"] = json!(whom);
                let e = client.fails("user.update", input).await;
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", message));
            }
        }
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (ada, owner, bot) = (s.member("ada").await, s.owner(), s.bot("bot").await);
        s.bot("other").await;
        // Has an account, and is not in this workspace.
        s.outside("eve", false).await;
        let mut events = ada.events().await;
        let long = "é".repeat(81);
        for (input, message, field) in [
            (json!({"name": " \u{202e}"}), "Enter a name.", "name"),
            (json!({"name": long}), "Use at most 80 characters.", "name"),
            (json!({"status": long}), "Use at most 80 characters.", "status"),
            (json!({"handle": "ada-l"}), "Change your handle in your account.", "handle"),
            (json!({"handle": "ada"}), "Change your handle in your account.", "handle"),
            (json!({"handle": "a b"}), "Use letters, numbers, dots, dashes and underscores.", "handle"),
            (
                json!({"avatar": 1, "remove_avatar": true}),
                "Give a picture, or take it away. Not both.",
                "remove_avatar",
            ),
        ] {
            // What is right in it does not count either.
            let mut input = input;
            if input.get("status").is_none() {
                input["status"] = json!("Never");
            }
            let e = ada.fails("user.update", input).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), Some(field));
        }
        for taken in ["ada", "olga", "other", "eve"] {
            let input = json!({"user": "bot", "handle": taken, "status": "Never"});
            for client in [&owner, &bot] {
                let e = client.fails("user.update", input.clone()).await;
                assert_eq!((e.status, e.message.as_str()), (409, "That handle is taken."), "{taken}");
                assert_eq!(e.field.as_deref(), Some("handle"));
            }
        }
        for input in [json!({"notify": "some"}), json!({"role": "owner"}), json!({"avatar": "1"}), json!({"name": 1})] {
            let e = ada.fails("user.update", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None));
        }
        let e = owner.fails("user.update", json!({"user": "nobody", "status": "x"})).await;
        assert_eq!((e.status, e.message.as_str()), (404, "That person doesn’t exist."));
        assert!(events.up_to_now().await.is_empty());

        let status: Value = json!("é".repeat(80));
        assert_eq!(ada.call("user.update", json!({"status": status})).await["user"]["status"], status);
    }
}
