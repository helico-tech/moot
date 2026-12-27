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

mod set_role {
    use serde_json::{Value, json};

    use crate::ops::{is, types};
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
            is(client.fails("user.set_role", to("cara", "admin")).await, 403, "Sign in with a browser to do this.");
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
    use crate::server::{TestServer, nothing};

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
        let place = s.app.store.read(newest_seq).await.unwrap();
        let mut hears = cara.events().await;

        let user = olga.call("user.deactivate", json!({"user": "@ben"})).await;
        assert_eq!((&user["id"], &user["deactivated_at"]), (&json!(ben.id), &json!(s.clock().now())));
        // As it was, so that they come back as they were.
        assert_eq!(user["role"], "admin");
        let told = hears.up_to_now().await;
        assert_eq!(types(&told), ["user.deactivated"]);
        assert_eq!((&told[0]["data"]["user"], told[0]["seq"].as_i64()), (&user, Some(place + 1)));

        is(ben.fails("client.boot", nothing()).await, 404, NO_WORKSPACE);
        assert_eq!(ben.call("account.show", nothing()).await["workspaces"]["count"], 0);
        for client in [&token, &his] {
            is(client.fails("client.boot", nothing()).await, 401, "Sign in to go on.");
        }
        hers.call("client.boot", nothing()).await;
        for token in links {
            let e = s.nobody().fails("invite.show", json!({"token": token})).await;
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
        s.nobody().call("invite.show", json!({"token": invite})).await;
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
        // As he was, with the session that he has. The token does not come back.
        let boot = ben.call("client.boot", nothing()).await;
        assert_eq!((&boot["me"]["user"], &user["role"]), (&user, &json!("admin")));
        assert_eq!(boot["channels"][0]["member_count"], 3);
        assert_eq!(ben.call("account.show", nothing()).await["workspaces"]["count"], 1);
        is(token.fails("client.boot", nothing()).await, 401, "Sign in to go on.");

        // Once more: nothing happens.
        let place = s.app.store.read(newest_seq).await.unwrap();
        assert_eq!(olga.call("user.reactivate", json!({"user": "benno"})).await, user);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), place);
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
