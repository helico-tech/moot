mod create {
    use std::sync::mpsc;
    use std::time::Duration;

    use moot_api::May;
    use moot_server::auth;
    use rmcp::model::CallToolRequestParams;
    use serde_json::json;

    use crate::access::NO_WORKSPACE;
    use crate::mcp;
    use crate::ops::{is, needs_another_key, refused_without_a_session};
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
            "id": 1, "user_id": ada.id, "name": "my laptop", "may": "write", "manage_until": null, "created_by": ada.id,
            "created_at": s.clock().now().0, "last_used_at": null, "last_hour": 0, "current": false,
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
        is(bot.fails("token.create", json!({"name": ""})).await, 403, "A bot cannot do this.");
        for client in [ada.with_token().await, s.owner().with_token().await] {
            // Said before anything about the input.
            for input in [json!({"name": ""}), json!({"name": "laptop"})] {
                let e = client.fails("token.create", input).await;
                needs_another_key(e);
            }
        }
        // Not even one that may manage: a token would make tokens for ever.
        let manages = ada.with_token_that(May::Manage).await;
        manages.needs_a_yes("token.create", json!({"name": "laptop"})).await;
        ada.call("token.revoke", json!({"token_id": 4})).await;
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
        ada.call("token.revoke", json!({"token_id": 6})).await;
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
        for (rest, field, message) in [
            (json!({"manage_days": 3}), "manage_days", "Only a token that may manage has days."),
            (json!({"may": "read", "manage_days": 3}), "manage_days", "Only a token that may manage has days."),
            (json!({"may": "manage", "manage_days": 0}), "manage_days", "manage_days is 1 to 90."),
            (json!({"may": "manage", "manage_days": 91}), "manage_days", "manage_days is 1 to 90."),
            (json!({"may": "all"}), "may", "may is read, write or manage."),
            (json!({"may": "manage", "user": "bot"}), "may", "A bot’s token can read or write."),
        ] {
            let mut input = json!({"name": "x"});
            input.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
            if input["user"] == "bot" {
                s.bot("bot").await;
            }
            let e = s.owner().fails("token.create", input).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some(field)));
        }
    }

    /// Its days end by themselves, and after that it can write: so a terminal goes on chatting.
    #[tokio::test]
    async fn one_that_may_manage() {
        for (days, given) in [(7, None), (1, Some(1)), (90, Some(90))] {
            let s = TestServer::start().await;
            let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
            let made = ben.call("token.create", json!({"name": "x", "may": "manage", "manage_days": given})).await;
            let end = s.clock().now().0 + days * 86_400_000;
            assert_eq!((&made["token"]["may"], &made["token"]["manage_until"]), (&json!("manage"), &json!(end)));
            let program = program(&ben, made["secret"].as_str().unwrap());
            let hers =
                async || ada.call("message.send", json!({"channel": "general", "text": "hi"})).await["id"].clone();
            program.call("webhook.list", nothing()).await;
            // One second before.
            let days = Duration::from_secs(days as u64 * 86_400);
            // Used halfway: 90 days without any use would end it.
            s.clock().advance(days / 2);
            program.call("client.boot", nothing()).await;
            s.clock().advance(days / 2 - Duration::from_secs(1));
            assert_eq!(program.call("token.list", nothing()).await["items"][0]["may"], "manage");
            program.call("message.delete", json!({"message_id": hers().await})).await;
            s.clock().advance(Duration::from_secs(1));
            let now = program.call("token.list", nothing()).await["items"][0].clone();
            assert_eq!((&now["may"], &now["manage_until"]), (&json!("write"), &json!(null)));
            for (op, input) in [("webhook.list", nothing()), ("message.delete", json!({"message_id": hers().await}))] {
                needs_another_key(program.fails(op, input).await);
            }
            program.call("message.send", json!({"channel": "general", "text": "hi"})).await;
        }
    }

    /// Else whoever is thrown out keeps a way in, when they ask for it at the right moment.
    #[tokio::test]
    async fn a_session_that_ends_meanwhile() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ends_before_issue(&s, ada, json!({"name": "laptop"})).await;
        assert_eq!(s.ask("SELECT json(count(*)) FROM tokens").await, 0);

        let ben = s.admin("ben").await;
        s.bot("stock").await;
        let input = json!({"name":"deploy", "user":"stock"});
        ben.call("token.create", input.clone()).await;
        let before = s.owner().call("workspace.list_actions", nothing()).await;
        ends_before_issue(&s, ben, input).await;
        assert_eq!(s.owner().call("workspace.list_actions", nothing()).await, before);
        assert_eq!(s.ask("SELECT json(count(*)) FROM tokens").await, 2);
    }

    async fn ends_before_issue(s: &TestServer, who: Client, input: serde_json::Value) {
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
        let client = who.clone();
        let asked = tokio::spawn(async move { client.fails("token.create", input).await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!asked.is_finished(), "it was refused before it wanted to write");
        who.call("auth.logout", nothing()).await;
        go.send(()).unwrap();
        writer.await.unwrap();
        is(asked.await.unwrap(), 401, "Sign in to go on.");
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
        used["last_hour"] = json!(1);
        assert_eq!(list["items"], json!([made[0]["token"], used]));
        // Whoever asks with it hears which one that is.
        used["current"] = json!(true);
        used["last_hour"] = json!(2);
        assert_eq!(program.call("token.list", nothing()).await["items"][1], used);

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
    use moot_api::May;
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

        // An admin ends that of a bot.
        ada.call("token.revoke", json!({"token_id": 2})).await;
        assert_eq!(two.fails("client.boot", nothing()).await.status, 401);
        let bot = s.bot("bot").await;
        let id = bot.call("token.list", nothing()).await["items"][0]["id"].clone();
        s.admin("ben").await.call("token.revoke", json!({"token_id": id})).await;
        assert_eq!(bot.fails("client.boot", nothing()).await.status, 401);
    }

    #[tokio::test]
    async fn a_different_displayed_age_is_still_the_same_use() {
        use moot_api::{RevokeToken, Role, Time};
        use moot_server::identity::{Caller, HOUR, Key};
        use moot_server::workspace_tokens::ask_revoke;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ada.with_token().await.call("client.boot", nothing()).await;
        let caller = Caller::new(ada.id, s.app.id, Role::Member, Key::Token(1), May::Write, None);
        let hour = s.clock().now().0 + HOUR;
        let previews = s.app.store.read(move |tx| {
            let input = RevokeToken { token_id: None, sure: true };
            let (before, _) = ask_revoke(tx, &caller, input.clone(), Time(hour - 1))?;
            let (after, _) = ask_revoke(tx, &caller, input, Time(hour))?;
            Ok((before, after))
        });
        let (before, after) = previews.await.unwrap();
        assert_ne!(before.lines, after.lines);
        assert_eq!(before.seen(), after.seen());
    }

    /// Whatever it may do, and it need not know its id: so signing out always works.
    #[tokio::test]
    async fn itself() {
        let s = TestServer::start().await;
        let (ada, robot) = (s.member("ada").await, s.bot("robot").await);
        for (person, may) in [(&ada, May::Read), (&ada, May::Write), (&ada, May::Manage), (&robot, May::Read)] {
            for by_id in [false, true] {
                let program = person.with_token_that(may).await;
                let all = program.call("token.list", nothing()).await["items"].clone();
                let own = all.as_array().unwrap().iter().find(|one| one["current"] == true).unwrap()["id"].clone();
                let handle = if person.id == ada.id { "ada" } else { "robot" };
                let input = if by_id { json!({"token_id": own}) } else { nothing() };
                let lines = [
                    format!("“a test”, of @{handle}, last used in the last hour"),
                    "This is the one that you are using.".into(),
                ];
                assert_eq!(program.asks("token.revoke", input.clone()).await["lines"], json!(lines));
                assert_eq!(program.call("token.revoke", input).await, nothing());
                assert_eq!(program.fails("client.boot", nothing()).await.status, 401);
            }
        }
        // And no other one, unless it may manage.
        let (reads, manages) = (ada.with_token_that(May::Read).await, ada.with_token_that(May::Manage).await);
        ada.with_token().await;
        let ids = ada.call("token.list", nothing()).await["items"].clone();
        let last = json!({"token_id": ids[2]["id"]});
        assert_eq!(reads.fails("token.revoke", last.clone()).await.status, 403);
        let asked = manages.asks("token.revoke", last.clone()).await;
        assert_eq!(asked["lines"], json!(["“a test”, of @ada, never used"]));
        manages.call("token.revoke", last).await;
        // A browser has none.
        let e = ada.fails("token.revoke", nothing()).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("token_id")));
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

/// A token does not work for ever by itself: contract.md, section 1, "What a token may do".
mod age {
    use std::time::Duration;

    use axum::http::Method;
    use moot_api::May;
    use moot_server::events::Times;
    use serde_json::json;

    use crate::ops::{is, needs_another_key};
    use crate::server::{Client, Options, TestServer, nothing};

    const DAY: Duration = Duration::from_secs(86_400);

    async fn works(client: &Client) -> bool {
        client.raw(client.request(Method::POST, &client.path("client.boot")).json(&nothing())).await.status() == 200
    }

    #[tokio::test]
    async fn ninety_days_without_use() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (never, used, idle) = (ada.with_token().await, ada.with_token().await, ada.with_token().await);
        let bot = s.bot("bot").await;
        s.clock().advance(80 * DAY);
        assert!(works(&used).await && works(&idle).await);
        s.clock().advance(10 * DAY - Duration::from_secs(1));
        let left = async || ada.with_session().await.call("token.list", nothing()).await["count"].clone();
        assert_eq!(left().await, 3);
        s.clock().advance(Duration::from_secs(1));
        // One that nobody used has its 90 days from when it was made.
        assert!(!works(&never).await);
        assert_eq!(left().await, 2, "the list has one that does not work");
        assert!(works(&used).await);
        s.clock().advance(80 * DAY);
        assert!(works(&used).await && !works(&idle).await);
        // A program can run once in a quarter.
        assert!(works(&bot).await);
    }

    #[tokio::test]
    async fn a_late_touch_cannot_revive_a_token() {
        use moot_server::store::{self, View};

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (never, used, bot) = (ada.with_token().await, ada.with_token().await, s.bot("bot").await);
        assert!(works(&used).await);
        s.clock().advance(90 * DAY);
        let now = s.clock().now();
        let touched = s.app.store.write(move |tx, _| {
            let mut used = Vec::new();
            for id in 1..=3 {
                store::use_token(tx, id, now, now)?;
                used.push(store::token(tx, id, View { now, mine: None })?.last_used_at);
            }
            Ok(used)
        });
        let used_at = touched.await.unwrap();
        assert_eq!(used_at[0], None);
        assert!(used_at[1].is_some_and(|at| at < now));
        assert_eq!(used_at[2], Some(now));
        assert!(!works(&never).await && !works(&used).await && works(&bot).await);
    }

    /// Whoever only listens, or only downloads, uses it too.
    #[tokio::test]
    async fn a_stream_and_a_download_are_use() {
        let times = Times { ping: Duration::from_millis(50), ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let ada = s.member("ada").await;
        let file = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
        let (listens, loads) = (ada.with_token().await, ada.with_token_that(May::Read).await);
        let (opens, mut stream) = (ada.with_token().await, listens.events().await);
        let used = async |id: usize| {
            s.ask("SELECT json_group_array(last_used_at) FROM (SELECT * FROM tokens ORDER BY id)").await[id - 1].clone()
        };
        for _ in 0..7 {
            s.clock().advance(13 * DAY);
            let now = s.clock().now().0;
            // The ping after that has noted it.
            while used(1).await != json!(now) {
                stream.next("ping").await;
            }
            let path = format!("/test/files/{file}/plan.pdf");
            assert_eq!(loads.raw(loads.request(Method::GET, &path)).await.status(), 200);
            assert_eq!(used(2).await, json!(now));
            // From its start.
            opens.events().await;
            assert_eq!(used(3).await, json!(now));
        }
        assert!(works(&listens).await && works(&loads).await && works(&opens).await);
    }

    /// Those of the server have the same 90 days, and a clean-up of their own.
    #[tokio::test]
    async fn those_of_the_server() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (never, used) = (ada.with_server_token(May::Read).await, ada.with_server_token(May::Read).await);
        s.clock().advance(80 * DAY);
        used.call("account.show", nothing()).await;
        s.clock().advance(10 * DAY);
        assert_eq!(never.fails("account.show", nothing()).await.status, 401);
        used.call("account.show", nothing()).await;
        let now = s.clock().now();
        s.server.accounts.write(move |tx, _| moot_server::store::clean_up_accounts(tx, now)).await.unwrap();
        assert_eq!(s.ask_server("SELECT json_group_array(id) FROM tokens").await, json!([2]));
    }

    /// A request can finish after the server token it started with has expired.
    #[tokio::test]
    async fn a_late_touch_cannot_revive_a_server_token() {
        use moot_server::{auth, store};

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let never = ada.with_server_token(May::Read).await;
        let used = ada.with_server_token(May::Read).await;
        used.call("account.show", nothing()).await;
        s.clock().advance(Duration::from_millis(1));
        let live = ada.with_server_token(May::Read).await;
        s.clock().advance(90 * DAY - Duration::from_millis(1));
        let now = s.clock().now();
        let keys = [&never, &used, &live].map(|client| auth::hash(client.token()));
        let touch = s.server.accounts.write(move |tx, _| {
            for hash in keys {
                store::use_account_token(tx, &hash, now, now)?;
            }
            Ok(())
        });
        touch.await.unwrap();
        for expired in [never, used] {
            assert_eq!(expired.fails("account.show", nothing()).await.status, 401);
        }
        s.clock().advance(Duration::from_millis(1));
        live.call("account.show", nothing()).await;
    }

    /// The hourly clean-up takes them away. Until then they do not work either.
    #[tokio::test]
    async fn the_clean_up() {
        let s = TestServer::start().await;
        s.member("ada").await.with_token().await;
        s.bot("bot").await;
        s.clock().advance(90 * DAY);
        let now = s.clock().now();
        s.app.store.write(move |tx, out| moot_server::store::clean_up(tx, out, now)).await.unwrap();
        assert_eq!(s.ask("SELECT json_group_array(user_id) FROM tokens").await, json!([3]));
    }

    /// Else one that they gave away as a member would be an admin's one day.
    #[tokio::test]
    async fn a_new_role_ends_the_managing() {
        let s = TestServer::start().await;
        let (eve, cara) = (s.member("eve").await, s.member("cara").await);
        for role in ["admin", "member"] {
            let gave = eve.with_token_that(May::Manage).await;
            let reads = eve.with_token_that(May::Read).await;
            gave.call("invite.list", nothing()).await;
            s.owner().call("user.set_role", json!({"user": "eve", "role": role})).await;
            let e = gave.fails("user.deactivate", json!({"user": cara.id})).await;
            if role == "admin" {
                needs_another_key(e);
            } else {
                is(e, 403, "Only an admin can do this.");
            }
            let mays = "SELECT json_group_array(DISTINCT may || ifnull(manage_until, '')) FROM tokens ORDER BY 1";
            let mut mays: Vec<String> = serde_json::from_value(s.ask(mays).await).unwrap();
            mays.sort();
            assert_eq!(mays, ["read", "write"], "{role}");
            gave.call("message.send", json!({"channel": "general", "text": "hi"})).await;
            assert_eq!(reads.fails("message.send", json!({"channel": "general", "text": "hi"})).await.status, 403);
        }
    }
}
