mod create {
    use std::sync::mpsc;
    use std::time::Duration;

    use moot_server::auth;
    use rmcp::model::CallToolRequestParams;
    use serde_json::json;

    use crate::access::NO_WORKSPACE;
    use crate::mcp;
    use crate::ops::{is, refused_without_a_session};
    use crate::server::{Client, TestServer, nothing};
    use crate::signing_in::meanwhile;

    /// Whoever has this secret, and nothing else.
    fn program(client: &Client, secret: &str) -> Client {
        let client = client.clone().without("cookie").without("sec-fetch-site");
        client.with("authorization", &format!("Bearer {secret}"))
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        let made = ada.call("token.create", json!({"name": "  my   laptop "})).await;
        let token = json!({
            "id": 1, "user_id": ada.id, "name": "my laptop", "created_by": ada.id, "created_at": s.clock().now().0,
            "last_used_at": null,
        });
        assert_eq!(made["token"], token);
        let secret = made["secret"].as_str().unwrap();
        assert!(secret.starts_with("moot_") && secret.len() == 48, "{secret}");
        let hash = auth::hash(secret).map(|b| format!("{b:02X}")).concat();
        assert_eq!(s.ask("SELECT json_array(hex(hash)) FROM tokens").await, json!([hash]));
        assert!(events.up_to_now().await.is_empty(), "nobody is told");

        // It is her, here and nowhere else.
        let program = program(&ada, secret);
        assert_eq!(program.call("client.boot", nothing()).await["me"]["user"]["id"], ada.id);
        assert_eq!(program.call("message.send", json!({"channel": "general", "text": "hi"})).await["user_id"], ada.id);
        s.workspace("other").await.member("ada").await;
        for (at, op) in [("other", "client.boot"), ("other", "token.list"), ("nowhere", "client.boot")] {
            assert_eq!(program.at(at).fails(op, nothing()).await.status, 401, "{op} at {at}");
        }
        for op in ["account.show", "passkey.list", "account.sign_in_link"] {
            assert_eq!(program.fails(op, nothing()).await.status, 401, "{op}");
        }
        assert!(program.call("server.info", nothing()).await["version"].is_string());

        // A secret is of one kind: no cookie is a token, and no token a cookie.
        let cookie = ada.header("cookie").split_once('=').unwrap().1;
        assert_eq!(self::program(&ada, cookie).fails("client.boot", nothing()).await.status, 401);
        let as_cookie = ada.clone().with("cookie", &format!("moot_session={secret}"));
        assert_eq!(as_cookie.fails("client.boot", nothing()).await.status, 401);
    }

    #[tokio::test]
    async fn for_a_bot() {
        let s = TestServer::start().await;
        let (bot, ben) = (s.bot("bot").await, s.admin("ben").await);
        let made = ben.call("token.create", json!({"name": "deploys", "user": "@bot"})).await;
        assert_eq!((&made["token"]["user_id"], &made["token"]["created_by"]), (&json!(bot.id), &json!(ben.id)));
        let program = program(&ben, made["secret"].as_str().unwrap());
        assert_eq!(program.call("client.boot", nothing()).await["me"]["user"]["handle"], "bot");
    }

    /// Whoever made it has seen the secret, and would go on reading what the bot reads.
    #[tokio::test]
    async fn for_a_bot_works_as_long_as_its_maker_is_an_admin() {
        for ends in ["role = 'member'", "deactivated_at = 1"] {
            let s = TestServer::start().await;
            let (bot, ben) = (s.bot("bot").await, s.admin("ben").await);
            let own = ben.with_token().await;
            let made = ben.call("token.create", json!({"name": "deploys", "user": "bot"})).await;
            let program = program(&ben, made["secret"].as_str().unwrap());
            // The one that the owner made.
            let (mut hers, mut stream) = (bot.events().await, program.events().await);
            let tools = mcp::connect(&program).await;
            tools.call_tool(CallToolRequestParams::new("client_boot")).await.unwrap();

            let (sql, id) = (format!("UPDATE users SET {ends} WHERE id = {}", ben.id), bot.id);
            let end = s.app.store.write(move |tx, out| {
                out.check.push(id);
                Ok(tx.execute(&sql, [])?)
            });
            end.await.unwrap();
            assert_eq!(stream.closed().await, (4401, "signed out".into()), "{ends}");
            assert_eq!(program.stream("").await.closed().await, (4401, "signed out".into()), "{ends}");
            is(program.fails("client.boot", nothing()).await, 401, "Sign in to go on.");
            assert!(tools.call_tool(CallToolRequestParams::new("client_boot")).await.is_err(), "MCP still lets it in");
            bot.call("client.boot", nothing()).await;
            assert!(hers.up_to_now().await.is_empty());
            // It is about bots only: a member has tokens of their own.
            if ends.starts_with("role") {
                own.call("client.boot", nothing()).await;
            }
        }
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("token.create", json!({"name": "laptop"})).await;
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await.keeping(), s.admin("ben").await, s.bot("bot").await);
        for client in [ada.with_token().await, s.owner().with_token().await, bot.clone()] {
            // Said before anything about the input.
            for input in [json!({"name": ""}), json!({"name": "laptop"})] {
                let e = client.fails("token.create", input).await;
                assert_eq!((e.status, e.message.as_str()), (403, "Sign in with a browser to do this."));
            }
        }
        let own = "Only they can do this: a token acts as its person.";
        for client in [&ben, &s.owner()] {
            is(client.fails("token.create", json!({"name": "x", "user": "ada"})).await, 403, own);
        }
        is(ada.fails("token.create", json!({"name": "x", "user": bot.id})).await, 403, "Only an admin can do this.");
        is(ada.fails("token.create", json!({"name": "x", "user": "eve"})).await, 404, "That person doesn’t exist.");
        // She may say who she is.
        ada.call("token.create", json!({"name": "x", "user": "ada"})).await;

        for _ in 0..48 {
            ada.call("token.create", json!({"name": "again"})).await;
        }
        let most = "There are already 50 tokens. Revoke one first.";
        is(ada.fails("token.create", json!({"name": "one more"})).await, 409, most);
        ada.call("token.revoke", json!({"token_id": 5})).await;
        ada.call("token.create", json!({"name": "one more"})).await;
        ben.call("token.create", json!({"name": "of somebody else"})).await;

        let (id, now) = (bot.id, s.clock().now());
        s.app.store.write(move |tx, _| moot_server::store::deactivate(tx, id, now)).await.unwrap();
        is(ben.fails("token.create", json!({"name": "x", "user": "bot"})).await, 409, "bot is deactivated.");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for (name, message) in [("", "Enter a name."), (" \u{200b}", "Enter a name.")] {
            let e = s.owner().fails("token.create", json!({"name": name})).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some("name")));
        }
        for wrong in [nothing(), json!({"name": "x".repeat(81)}), json!({"name": 1}), json!({"name": "x", "days": 1})] {
            assert_eq!(s.owner().fails("token.create", wrong).await.code, "invalid");
        }
        assert_eq!(s.ask("SELECT json(count(*)) FROM tokens").await, 0);
    }

    /// Else whoever is thrown out keeps a way in, when they ask for it at the right moment.
    #[tokio::test]
    async fn a_session_that_ends_meanwhile() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (holds, held) = mpsc::channel::<()>();
        let (go, wait) = mpsc::channel::<()>();
        let store = s.app.store.clone();
        let writer = tokio::spawn(async move {
            let write = store.write(move |_, _| {
                holds.send(()).unwrap();
                wait.recv().unwrap();
                Ok(())
            });
            write.await.unwrap();
        });
        tokio::task::spawn_blocking(move || held.recv().unwrap()).await.unwrap();
        let client = ada.clone();
        let asked = tokio::spawn(async move { client.fails("token.create", json!({"name": "laptop"})).await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!asked.is_finished(), "it was refused before it wanted to write");
        ada.call("auth.logout", nothing()).await;
        go.send(()).unwrap();
        writer.await.unwrap();
        is(asked.await.unwrap(), 401, "Sign in to go on.");
        assert_eq!(s.ask("SELECT json(count(*)) FROM tokens").await, 0);
    }

    /// Those that were there went with it, and this one would come back when they do.
    #[tokio::test]
    async fn somebody_who_is_out_or_no_admin_meanwhile() {
        let s = TestServer::start().await;
        let (ben, _) = (s.admin("ben").await, s.bot("bot").await);
        let made = "SELECT json(count(*)) FROM tokens";
        let before = s.ask(made).await;
        let for_the_bot = json!({"name": "deploys", "user": "bot"});
        let no_admin = "UPDATE users SET role = 'member' WHERE handle = 'ben'";
        let e = meanwhile(&s.app.store, &ben, "token.create", for_the_bot, no_admin).await;
        is(e, 403, "Only an admin can do this.");
        let out = "UPDATE users SET deactivated_at = 1 WHERE handle = 'ben'";
        is(meanwhile(&s.app.store, &ben, "token.create", json!({"name": "laptop"}), out).await, 404, NO_WORKSPACE);
        assert_eq!(s.ask(made).await, before);
    }
}

mod list {
    use serde_json::json;

    use crate::ops::{is, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.admin("ben").await, s.bot("bot").await);
        let empty = json!({"items": [], "count": 0, "limit": 50, "truncated": false, "next_cursor": null});
        assert_eq!(ada.call("token.list", nothing()).await, empty);
        let mut made = Vec::new();
        for name in ["laptop", "script"] {
            made.push(ada.call("token.create", json!({"name": name})).await);
        }
        ben.call("token.create", json!({"name": "his own"})).await;
        let bearer = format!("Bearer {}", made[1]["secret"].as_str().unwrap());
        let program = ada.clone().without("cookie").with("authorization", &bearer);
        // The oldest first, and with it which one is used. The secret is not in it.
        let list = program.call("token.list", nothing()).await;
        assert_eq!((&list["count"], &list["items"][0]), (&json!(2), &made[0]["token"]));
        let list = ada.call("token.list", json!({"user": "ada"})).await;
        let mut used = made[1]["token"].clone();
        used["last_used_at"] = json!(s.clock().now().0);
        assert_eq!(list["items"], json!([made[0]["token"], used]));

        // Of a bot, for itself and for an admin.
        assert_eq!(bot.call("token.list", nothing()).await["count"], 1);
        let of_the_bot = ben.call("token.list", json!({"user": "bot"})).await;
        assert_eq!((&of_the_bot["count"], &of_the_bot["items"][0]["user_id"]), (&json!(1), &json!(bot.id)));
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("token.list", nothing()).await;
        let s = TestServer::start().await;
        let (ada, bot) = (s.member("ada").await, s.bot("bot").await);
        for client in [&bot, &s.admin("ben").await, &s.owner()] {
            let own = "Only they can do this: a token acts as its person.";
            is(client.fails("token.list", json!({"user": ada.id})).await, 403, own);
        }
        is(ada.fails("token.list", json!({"user": "bot"})).await, 403, "Only an admin can do this.");
        is(ada.fails("token.list", json!({"user": "eve"})).await, 404, "That person doesn’t exist.");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for wrong in [json!({"limit": 1}), json!({"user": [1]}), json!([])] {
            assert_eq!(s.owner().fails("token.list", wrong).await.code, "invalid");
        }
    }
}

mod revoke {
    use rmcp::model::CallToolRequestParams;
    use serde_json::json;

    use crate::mcp;
    use crate::ops::{is, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        let (one, two) = (ada.with_token().await, ada.with_token().await);
        let tools = mcp::connect(&one).await;
        tools.call_tool(CallToolRequestParams::new("client_boot")).await.unwrap();
        assert_eq!(ada.call("token.revoke", json!({"token_id": 1})).await, nothing());
        assert_eq!(one.fails("client.boot", nothing()).await.status, 401);
        assert!(tools.call_tool(CallToolRequestParams::new("client_boot")).await.is_err(), "MCP still lets it in");
        two.call("client.boot", nothing()).await;
        assert!(events.up_to_now().await.is_empty(), "nobody is told");
        is(ada.fails("token.revoke", json!({"token_id": 1})).await, 404, "That token doesn’t exist.");

        // An admin ends that of a bot. A program ends none, also not its own: see `access.rs`.
        ada.call("token.revoke", json!({"token_id": 2})).await;
        assert_eq!(two.fails("client.boot", nothing()).await.status, 401);
        let bot = s.bot("bot").await;
        let id = bot.call("token.list", nothing()).await["items"][0]["id"].clone();
        s.admin("ben").await.call("token.revoke", json!({"token_id": id})).await;
        assert_eq!(bot.fails("client.boot", nothing()).await.status, 401);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("token.revoke", json!({"token_id": 1})).await;
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (hers, bot) = (ada.with_token().await, s.bot("bot").await);
        let none = "That token doesn’t exist.";
        for client in [&s.admin("ben").await, &s.owner()] {
            is(client.fails("token.revoke", json!({"token_id": 1})).await, 404, none);
        }
        is(ada.fails("token.revoke", json!({"token_id": 2})).await, 404, none);
        hers.call("client.boot", nothing()).await;
        bot.call("client.boot", nothing()).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for wrong in [nothing(), json!({"token_id": "1"}), json!({"token_id": 1, "x": 1})] {
            assert_eq!(ada.fails("token.revoke", wrong).await.code, "invalid");
        }
    }
}
