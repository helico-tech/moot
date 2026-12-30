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
            (json!({"limit": -1}), Some("limit")),
            (json!({"limit": "2"}), Some("limit")),
            (json!({"role": "admin"}), Some("role")),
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
        for (input, field) in [
            (nothing(), "user"),
            (wrong(json!(null)), "user"),
            (wrong(json!(1.5)), "user"),
            (wrong(json!(["ada"])), "user"),
            (json!({"user": 1, "x": 1}), "x"),
        ] {
            let e = ada.fails("user.show", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)), "{input}");
        }
    }
}

mod update {
    use std::time::Duration;

    use moot_api::May;
    use moot_server::store::{self, Transaction};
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
        let input = json!({"name": " Ada  Lovelace ", "status": "At the\nworkshop", "avatar_id": picture});
        let me = ada.call("user.update", input).await;
        let mut expected = ada.call("client.boot", nothing()).await["me"].clone();
        assert_eq!(me, expected);
        assert_eq!(
            [&me["user"]["name"], &me["user"]["status"], &me["user"]["avatar_url"], &me["notify"]],
            [
                &json!("Ada Lovelace"),
                &json!("At the workshop"),
                &json!(format!("/test/files/{picture}/me.png")),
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

    #[tokio::test]
    async fn a_bot_rename_receipt_is_not_an_alias() {
        let s = TestServer::start().await;
        let (bot, ada, ben) = (s.bot("old").await, s.admin("ada").await, s.admin("ben").await);
        let picture = ada.upload("bot.png", "image/png", b"\x89PNG\r\n\x1a\n").await;
        let input = json!({"user":" @OLD ", "handle":"@Builds", "avatar_id":picture, "name":"Build  bot",
                           "status":"On\nduty", "notify":"none"});
        let answer = ada.call("user.update", input.clone()).await;
        let count = "SELECT json(count(*)) FROM bot_renames";
        assert_eq!(s.ask(count).await, 1);
        assert_eq!(s.ask("SELECT json_array(length(selector), length(proof)) FROM bot_renames").await, json!([32, 32]));
        let seq = s.app.store.read(store::newest_seq).await.unwrap();
        let normalized = json!({"handle":"builds", "name":"Build bot", "status":"On duty", "user":"old",
                                "notify":"none", "avatar_id":picture, "remove_avatar":false});
        let token = ada.with_token_that(May::Manage).await;
        assert_eq!(token.call("user.update", normalized).await, answer);
        assert_eq!(ada.fails("user.show", json!({"user":"old"})).await.status, 404);
        for who in [&ben, &bot, &ada.with_token().await] {
            assert_eq!(who.fails("user.update", input.clone()).await.status, 404);
        }
        for field in ["handle", "name", "status", "notify", "avatar_id"] {
            let mut changed = input.clone();
            changed.as_object_mut().unwrap().remove(field);
            let e = ada.fails("user.update", changed).await;
            assert_eq!((e.status, e.message.as_str()), (404, "That person doesn’t exist."));
        }
        let mut bad = input.clone();
        bad["remove_avatar"] = json!(true);
        assert_eq!(ada.fails("user.update", bad).await.status, 400);
        assert_eq!(ada.call("user.update", input.clone()).await, answer);
        assert_eq!(s.app.store.read(store::newest_seq).await.unwrap(), seq);
        assert_eq!(s.ask("SELECT json(count(*)) FROM actions WHERE op = 'user.update'").await, 1);

        // Even a private setting changed and then changed back ends this receipt.
        for level in ["all", "none"] {
            bot.call("user.update", json!({"notify":level})).await;
        }
        assert_eq!(s.ask(count).await, 0);
        assert_eq!(ada.fails("user.update", input).await.status, 404);
        let own = json!({"user":"builds", "handle":"next", "remove_avatar":true});
        let after = bot.call("user.update", own.clone()).await;
        assert_eq!(bot.call("user.update", own.clone()).await, after);
        assert_eq!(s.ask(count).await, 1);
        bot.call("user.update", json!({"user":bot.id.to_string(), "handle":"final"})).await;
        assert_eq!(bot.fails("user.update", own).await.status, 404);
        assert_eq!(bot.fails("user.update", json!({"user":"next", "handle":"final"})).await.status, 404);
        assert_eq!(s.ask(count).await, 0);
    }

    #[tokio::test]
    async fn a_bot_rename_ends_on_handle_reuse_repair_or_loss_of_authority() {
        let s = TestServer::start().await;
        let (bot, ada) = (s.bot("old").await, s.admin("ada").await);
        let change = json!({"user":"old", "handle":"builds", "status":"first"});
        ada.call("user.update", change.clone()).await;
        let replacement = s.bot("old").await;
        assert_eq!(ada.fails("user.update", change.clone()).await.status, 409);
        assert_eq!(replacement.call("user.update", nothing()).await["user"]["status"], "");
        replacement.call("user.update", json!({"handle":"other"})).await;
        assert_eq!(ada.fails("user.update", change).await.status, 404);

        let change = json!({"user":"builds", "handle":"working"});
        ada.call("user.update", change.clone()).await;
        let id = bot.id;
        s.app
            .store
            .write(move |tx, _| {
                store::set_handles(tx, &[(id, "working-2".into())])?;
                store::set_handles(tx, &[(id, "working".into())])
            })
            .await
            .unwrap();
        assert_eq!(ada.fails("user.update", change).await.status, 404);
        let change = json!({"user":"working", "handle":"worked"});
        ada.call("user.update", change.clone()).await;
        for role in ["member", "admin"] {
            s.owner().call("user.set_role", json!({"user":ada.id, "role":role})).await;
            assert_eq!(ada.fails("user.update", change.clone()).await.status, 404);
        }
        let change = json!({"user":"worked", "handle":"done"});
        ada.call("user.update", change.clone()).await;
        s.owner().call("user.deactivate", json!({"user":bot.id})).await;
        s.owner().call("user.reactivate", json!({"user":bot.id})).await;
        assert_eq!(ada.fails("user.update", change).await.status, 404);
    }

    #[tokio::test]
    async fn a_bot_rename_before_upgrade_has_no_receipt() {
        let s = TestServer::start().await;
        let id = s.bot("prior").await.id;
        let input = json!({"user":"prior", "handle":"current"});
        s.owner().call("user.update", input.clone()).await;
        // Reopen the previous schema with an existing user and a recorded action, but no receipt.
        s.app
            .store
            .write(|tx, _| {
                let back = match tx {
                    Transaction::Postgres(_) => "DROP TABLE bot_renames; UPDATE moot_schema SET version = 2",
                    Transaction::Sqlite(_) => "DROP TABLE bot_renames; PRAGMA user_version = 14",
                };
                Ok(tx.execute_batch(back)?)
            })
            .await
            .unwrap();
        let s = s.restart().await;
        assert_eq!(s.owner().fails("user.update", input).await.status, 404);
        let change = json!({"user":"current", "handle":"next"});
        let done = s.owner().call("user.update", change.clone()).await;
        assert_eq!(done["user"]["id"], id);
        assert_eq!(s.owner().call("user.update", change).await, done);
    }

    /// The dialog sends the handle also when only the name is another one.
    #[tokio::test]
    async fn a_bot_keeps_a_handle_that_an_account_has_taken() {
        let s = TestServer::start().await;
        let bot = s.bot("bot").await;
        s.member("ada").await;
        let gus = s.workspace("other").await.member("gus").await;
        gus.call("account.update", json!({"handle": "bot"})).await;
        let olga = s.owner();
        let me = olga.call("user.update", json!({"user": bot.id, "handle": "@Bot", "name": "Build bot"})).await;
        assert_eq!([&me["user"]["handle"], &me["user"]["name"]], ["bot", "Build bot"]);
        for taken in ["ada", "olga"] {
            let e = olga.fails("user.update", json!({"user": bot.id, "handle": taken, "name": "Never"})).await;
            assert_eq!((e.status, e.message.as_str()), (409, "That handle is taken."), "{taken}");
        }
        // Once it has let go of it, it is that of the account alone.
        olga.call("user.update", json!({"user": bot.id, "handle": "builds"})).await;
        assert_eq!(olga.fails("user.update", json!({"user": bot.id, "handle": "bot"})).await.status, 409);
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
                json!({"avatar_id": 1, "remove_avatar": true}),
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
        for (input, field) in [
            (json!({"notify": "some"}), "notify"),
            (json!({"role": "owner"}), "role"),
            (json!({"avatar_id": "1"}), "avatar_id"),
            (json!({"name": 1}), "name"),
        ] {
            let e = ada.fails("user.update", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        let e = owner.fails("user.update", json!({"user": "nobody", "status": "x"})).await;
        assert_eq!((e.status, e.message.as_str()), (404, "That person doesn’t exist."));
        assert!(events.up_to_now().await.is_empty());

        let status: Value = json!("é".repeat(80));
        assert_eq!(ada.call("user.update", json!({"status": status})).await["user"]["status"], status);
    }
}

mod set_role {
    use moot_api::May;
    use serde_json::{Value, json};

    use crate::ops::{is, needs_another_key, types};
    use crate::server::{TestServer, nothing};

    fn to(user: &str, role: &str) -> Value {
        json!({"user": user, "role": role})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (olga, ben, cara) = (s.owner(), s.member("ben").await, s.member("cara").await);
        let mut hers = cara.events().await;
        let user = olga.call("user.set_role", to("@ben", "admin")).await;
        assert_eq!((&user["id"], &user["role"]), (&json!(ben.id), &json!("admin")));
        assert_eq!(ben.call("client.boot", nothing()).await["me"]["user"], user);
        // The same once more changes nothing, and nobody hears of it.
        assert_eq!(olga.call("user.set_role", to("ben", "admin")).await, user);
        // An admin makes others, and can step down.
        ben.call("user.set_role", to("cara", "admin")).await;
        ben.call("user.set_role", to("ben", "member")).await;
        is(ben.fails("user.set_role", to("cara", "member")).await, 403, "Only an admin can do this.");
        // An owner makes another one, and then can step down too.
        olga.call("user.set_role", to("cara", "owner")).await;
        olga.call("user.set_role", to("olga", "member")).await;

        let told = hers.up_to_now().await;
        assert_eq!(types(&told), ["user.updated"; 5]);
        let roles: Vec<_> =
            told.iter().map(|e| ["handle", "role"].map(|key| e["data"]["user"][key].as_str().unwrap())).collect();
        let all = [["ben", "admin"], ["cara", "admin"], ["ben", "member"], ["cara", "owner"], ["olga", "member"]];
        assert_eq!(roles, all);
        assert_eq!(told[0]["data"]["user"], user);
    }

    /// They know the secrets, and could go on reading what the bot reads.
    #[tokio::test]
    async fn takes_the_tokens_that_they_made_for_bots() {
        let s = TestServer::start().await;
        let ben = s.admin("ben").await;
        let (his, hers) = (s.bot("his").await, s.bot("hers").await);
        let own = ben.with_token().await;
        let made = format!("UPDATE tokens SET created_by = {} WHERE user_id = {}", ben.id, his.id);
        s.app.store.write(move |tx, _| Ok(tx.execute(&made, [])?)).await.unwrap();
        let mut stream = his.events().await;
        // To owner and back to admin: he is still one who has bots.
        for role in ["owner", "admin"] {
            s.owner().call("user.set_role", to("ben", role)).await;
        }
        his.call("client.boot", nothing()).await;

        // Whoever does it with a program reads that first.
        let program = s.owner().with_token_that(May::Manage).await;
        let asked = program.needs_a_yes("user.set_role", to("ben", "member")).await;
        let lines = json!([
            "@ben, “ben”: from admin to member",
            "Bots whose token they made, and webhooks they made, stop until an admin makes new ones.",
        ]);
        assert_eq!(asked["about"]["lines"], lines);
        s.owner().call("user.set_role", to("ben", "member")).await;
        assert_eq!(stream.closed().await, (4401, "signed out".into()));
        is(his.fails("client.boot", nothing()).await, 401, "Sign in to go on.");
        for client in [&hers, &own, &ben] {
            client.call("client.boot", nothing()).await;
        }
    }

    #[tokio::test]
    async fn refused() {
        crate::ops::refused_without_a_session("user.set_role", to("olga", "member")).await;
        let s = TestServer::start().await;
        let (olga, ben, cara) = (s.owner(), s.admin("ben").await, s.member("cara").await);
        let mut events = cara.events().await;
        let owners = "Only an owner can do this.";
        // Nobody rises by themselves, and an admin does nothing to an owner.
        is(cara.fails("user.set_role", to("cara", "admin")).await, 403, "Only an admin can do this.");
        for input in [to("ben", "owner"), to("cara", "owner"), to("olga", "member"), to("olga", "owner")] {
            is(ben.fails("user.set_role", input).await, 403, owners);
        }
        for client in [olga.with_token().await, ben.with_token().await] {
            needs_another_key(client.fails("user.set_role", to("cara", "admin")).await);
        }
        // The last owner stays. One who was taken out is none.
        let last = "Make someone else an owner first.";
        for role in ["admin", "member"] {
            is(olga.fails("user.set_role", to("olga", role)).await, 409, last);
        }
        let gone = s.gone("gus").await;
        let sql = format!("UPDATE users SET role = 'owner' WHERE id = {}", gone.id);
        s.app.store.write(move |tx, _| Ok(tx.execute(&sql, [])?)).await.unwrap();
        is(olga.fails("user.set_role", to("olga", "member")).await, 409, last);
        assert!(events.up_to_now().await.is_empty());
    }

    /// Two owners who take it from each other: one is left, whoever comes first.
    #[tokio::test]
    async fn of_two_at_once_one_stays() {
        let s = TestServer::start().await;
        let (olga, ola) = (s.owner(), s.person("ola", moot_api::Role::Owner).await);
        for client in [&olga, &ola] {
            assert_eq!(client.call("client.boot", nothing()).await["me"]["user"]["role"], "owner");
        }
        let ask = |client: &crate::server::Client, whom: &str| {
            let (client, input) = (client.clone(), to(whom, "member"));
            tokio::spawn(async move {
                let path = client.path("user.set_role");
                client.raw(client.request(axum::http::Method::POST, &path).json(&input)).await.status().as_u16()
            })
        };
        let (one, other) = (ask(&olga, "ola"), ask(&ola, "olga"));
        let mut got = [one.await.unwrap(), other.await.unwrap()];
        got.sort();
        assert_eq!(got, [200, 403]);
        assert_eq!(s.ask("SELECT json(count(*)) FROM users WHERE role = 'owner'").await, 1);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (olga, _bot, _gone) = (s.owner(), s.bot("bot").await, s.gone("gus").await);
        is(olga.fails("user.set_role", to("nobody", "admin")).await, 404, "That person doesn’t exist.");
        is(olga.fails("user.set_role", to("bot", "admin")).await, 400, "A bot can’t be an admin or an owner.");
        is(olga.fails("user.set_role", to("gus", "admin")).await, 409, "gus is deactivated.");
        for input in [nothing(), json!({"user": "olga"}), json!({"role": "admin"}), to("olga", "king"), to("olga", "")]
        {
            let e = olga.fails("user.set_role", input.clone()).await;
            assert_eq!((e.status, e.code.as_str()), (400, "invalid"), "{input}");
        }
    }
}

mod deactivate {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::access::NO_WORKSPACE;
    use crate::ops::{is, types};
    use crate::samples::Browser;
    use crate::server::{TestServer, nothing};

    const DEVICE: &str = "https://fcm.googleapis.com/fcm/send/";

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (olga, ben, cara) = (s.owner(), s.admin("ben").await, s.member("cara").await);
        let (his, hers) = (s.bot("his").await, s.bot("hers").await);
        let token = ben.with_token().await;
        let made = format!("UPDATE tokens SET created_by = {} WHERE user_id = {}", ben.id, his.id);
        s.app.store.write(move |tx, _| Ok(tx.execute(&made, [])?)).await.unwrap();
        let said = ben.call("message.send", json!({"channel": "general", "text": "I was here"})).await;
        // Whoever made it: he can have the link of any.
        let links = [olga.invite(nothing()).await, ben.invite(nothing()).await, cara.invite(nothing()).await];
        // Nothing of here reaches their devices any more.
        for (client, name) in [(&ben, "ben"), (&cara, "cara")] {
            client.call("push.keep", Browser::at(&format!("{DEVICE}{name}")).input()).await;
        }
        let place = s.app.store.read(newest_seq).await.unwrap();
        let mut hears = cara.events().await;

        let user = olga.call("user.deactivate", json!({"user": "@ben"})).await;
        assert_eq!((&user["id"], &user["deactivated_at"]), (&json!(ben.id), &json!(s.clock().now())));
        // As it was, so that they come back as they were.
        assert_eq!(user["role"], "admin");
        let devices = s.ask("SELECT json_group_array(endpoint) FROM push_subscriptions").await;
        assert_eq!(devices, json!([format!("{DEVICE}cara")]));
        let told = hears.up_to_now().await;
        assert_eq!(types(&told), ["user.deactivated"]);
        assert_eq!((&told[0]["data"]["user"], told[0]["seq"].as_i64()), (&user, Some(place + 1)));

        is(ben.fails("client.boot", nothing()).await, 404, NO_WORKSPACE);
        assert_eq!(ben.call("account.show", nothing()).await["workspaces"].as_array().unwrap().len(), 0);
        for client in [&token, &his] {
            is(client.fails("client.boot", nothing()).await, 401, "Sign in to go on.");
        }
        hers.call("client.boot", nothing()).await;
        for token in links {
            let e = s.nobody().fails("invite.show", s.link(&token)).await;
            assert_eq!((e.status, e.message.as_str()), (410, "This invite was cancelled."));
            let input = json!({"token": token, "handle": "benno", "name": "Ben"});
            assert_eq!(s.nobody().fails("invite.start", input).await.status, 410);
        }
        assert_eq!(olga.call("invite.list", nothing()).await["count"], 0);
        // What he wrote stays, and he counts no more.
        assert_eq!(cara.call("message.show", json!({"message_id": said["id"]})).await, said);
        assert_eq!(cara.call("channel.show", json!({"channel": "general"})).await["member_count"], 2);
        let sql = "SELECT json(count(*)) FROM members m JOIN users u ON u.id = m.user_id WHERE u.handle = 'ben'";
        assert_eq!(s.ask(sql).await, 1);
    }

    /// A bot has no invite, and nothing to come in with as somebody new.
    #[tokio::test]
    async fn a_bot_ends_no_invites() {
        let s = TestServer::start().await;
        let bot = s.bot("bot").await;
        let invite = s.owner().invite(nothing()).await;
        s.owner().call("user.deactivate", json!({"user": "bot"})).await;
        is(bot.fails("client.boot", nothing()).await, 401, "Sign in to go on.");
        s.nobody().call("invite.show", s.link(&invite)).await;
    }

    #[tokio::test]
    async fn twice() {
        let s = TestServer::start().await;
        let olga = s.owner();
        s.member("ben").await;
        let first = olga.call("user.deactivate", json!({"user": "ben"})).await;
        s.clock().advance(std::time::Duration::from_secs(60));
        let invite = olga.invite(nothing()).await;
        let place = s.app.store.read(newest_seq).await.unwrap();
        assert_eq!(olga.call("user.deactivate", json!({"user": "ben"})).await, first);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), place);
        s.nobody().call("invite.show", s.link(&invite)).await;
    }

    #[tokio::test]
    async fn refused() {
        crate::ops::refused_without_a_session("user.deactivate", json!({"user": "olga"})).await;
        let s = TestServer::start().await;
        let (olga, ben, cara) = (s.owner(), s.admin("ben").await, s.member("cara").await);
        let ola = s.person("ola", moot_api::Role::Owner).await;
        let mut events = cara.events().await;
        let whom = |handle: &str| json!({"user": handle});
        for handle in ["ben", "cara", "olga"] {
            is(cara.fails("user.deactivate", whom(handle)).await, 403, "Only an admin can do this.");
        }
        is(ben.fails("user.deactivate", whom("olga")).await, 403, "Only an owner can do this.");
        for (client, own) in [(&olga, "olga"), (&ben, "ben")] {
            is(client.fails("user.deactivate", whom(own)).await, 409, "You can’t deactivate yourself.");
        }
        assert!(events.up_to_now().await.is_empty());
        // One owner can do it to another, and the last one is left.
        ola.call("user.deactivate", whom("olga")).await;
        is(ola.fails("user.deactivate", whom("ola")).await, 409, "You can’t deactivate yourself.");
        is(ben.fails("user.reactivate", whom("olga")).await, 403, "Only an owner can do this.");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        for user in [json!(0), json!(999), json!("nobody"), json!("")] {
            let e = olga.fails("user.deactivate", json!({"user": user})).await;
            is(e, 404, "That person doesn’t exist.");
        }
        for input in [nothing(), json!({"user": Value::Null}), json!({"user": [1]}), json!({"user": "olga", "x": 1})] {
            assert_eq!(olga.fails("user.deactivate", input.clone()).await.status, 400, "{input}");
        }
    }
}

mod reactivate {
    use moot_api::{May, Role};
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::ops::{is, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (olga, ben, cara) = (s.owner(), s.admin("ben").await, s.member("cara").await);
        let token = ben.with_token().await;
        olga.call("user.deactivate", json!({"user": "ben"})).await;
        // It is the handle of his account, and goes on being that.
        ben.call("account.update", json!({"handle": "benno"})).await;
        let mut hears = cara.events().await;

        let user = olga.call("user.reactivate", json!({"user": "benno"})).await;
        assert_eq!((&user["id"], &user["deactivated_at"]), (&json!(ben.id), &json!(null)));
        let told = hears.up_to_now().await;
        assert_eq!(types(&told), ["user.updated"]);
        assert_eq!(told[0]["data"]["user"], user);
        // With the session that he has, and a member: he was an admin. The token does not come back.
        let boot = ben.call("client.boot", nothing()).await;
        assert_eq!((&boot["me"]["user"], &user["role"]), (&user, &json!("member")));
        assert_eq!(boot["channels"][0]["member_count"], 3);
        assert_eq!(ben.call("account.show", nothing()).await["workspaces"].as_array().unwrap().len(), 1);
        is(token.fails("client.boot", nothing()).await, 401, "Sign in to go on.");

        // Once more: nothing happens, also not to the role that he got since.
        let user = olga.call("user.set_role", json!({"user": "benno", "role": "admin"})).await;
        let place = s.app.store.read(newest_seq).await.unwrap();
        assert_eq!(olga.call("user.reactivate", json!({"user": "benno"})).await, user);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), place);
    }

    /// A role is given in a browser, with a passkey. A token that may manage is not a way around that.
    #[tokio::test]
    async fn with_a_token() {
        let s = TestServer::start().await;
        let (ben, cleo) = (s.admin("ben").await, s.admin("cleo").await);
        let ola = s.person("ola", Role::Owner).await;
        let program = ben.with_token_that(May::Manage).await;
        let cleo_is = json!({"user": "cleo"});
        assert_eq!(program.asks("user.deactivate", cleo_is.clone()).await["lines"][0], "@cleo, “cleo”");
        program.call("user.deactivate", cleo_is.clone()).await;
        assert_eq!(program.call("user.reactivate", cleo_is).await["role"], "member");
        assert_eq!(cleo.call("client.boot", nothing()).await["me"]["user"]["role"], "member");

        // An owner is let in only by an owner.
        let ola_is = json!({"user": "ola"});
        s.owner().call("user.deactivate", ola_is.clone()).await;
        is(program.fails("user.reactivate", ola_is.clone()).await, 403, "Only an owner can do this.");
        let hers = s.owner().with_token_that(May::Manage).await;
        assert_eq!(hers.call("user.reactivate", ola_is).await["role"], "member");
        assert_eq!(ola.call("client.boot", nothing()).await["me"]["user"]["role"], "member");
    }

    #[tokio::test]
    async fn refused() {
        crate::ops::refused_without_a_session("user.reactivate", json!({"user": "olga"})).await;
        let s = TestServer::start().await;
        let (gone, cara) = (s.gone("gus").await, s.member("cara").await);
        let mut events = cara.events().await;
        is(cara.fails("user.reactivate", json!({"user": "gus"})).await, 403, "Only an admin can do this.");
        assert_eq!(gone.fails("user.reactivate", json!({"user": "gus"})).await.status, 404);
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        is(s.owner().fails("user.reactivate", json!({"user": "nobody"})).await, 404, "That person doesn’t exist.");
        for input in [nothing(), json!({"user": 1.5}), json!({"user": 1, "role": "admin"})] {
            assert_eq!(s.owner().fails("user.reactivate", input.clone()).await.status, 400, "{input}");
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
        // Another admin can do it too.
        s.owner().call("user.create_bot", bot("other", "Other")).await;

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
        let now = s.clock().now();
        s.server.accounts.write(move |tx, _| store::change_handle(tx, ada.account, "stock", now)).await.unwrap();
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
