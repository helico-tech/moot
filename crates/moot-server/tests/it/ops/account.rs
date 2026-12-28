mod show {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (zoo, dock) = (s.workspace("zoo").await, s.workspace("dock").await);
        zoo.member("ben").await;
        dock.member("ben").await;
        let there = dock.admin("ada").await;
        assert_ne!(there.account, there.id);

        let mine = |id: i64, address: &str, name: &str, role: &str, unread: bool, mentions: i64| {
            json!({
                "id": id, "address": address, "name": name, "role": role, "unread": unread, "mention_count": mentions,
                "deleted_at": null, "gone_at": null, "deleted_by_handle": null,
            })
        };
        let shown = ada.call("account.show", nothing()).await;
        // By name, and only those that she is in.
        assert_eq!(
            shown,
            json!({
                "account": {
                    "id": ada.account, "handle": "ada", "name": "ada", "server_admin": false,
                    "created_at": s.clock().now(),
                },
                "connected": false,
                "sign_in_links": [],
                "workspaces": [
                    mine(dock.app.id, "dock", "dock", "admin", false, 0),
                    mine(1, "test", "Test", "member", false, 0),
                ],
            })
        );
        // The same from everywhere: it is about the account.
        assert_eq!(there.call("account.show", nothing()).await, shown);

        // As the sidebar says it: what I hear nothing of does not count, and neither does what is archived.
        let olga = dock.owner();
        let tell = async |channel: &str, text: &str| {
            olga.call("message.send", json!({"channel": channel, "text": text})).await;
        };
        for name in ["quiet", "old"] {
            olga.call("channel.create", json!({"name": name})).await;
            there.call("channel.join", json!({"channel": name})).await;
            tell(name, "@ada look").await;
        }
        there.call("channel.set_notify", json!({"channel": "quiet", "notify": "none"})).await;
        olga.call("channel.archive", json!({"channel": "old"})).await;
        let of_dock = async || ada.call("account.show", nothing()).await["workspaces"][0].clone();
        assert_eq!(of_dock().await, mine(dock.app.id, "dock", "dock", "admin", false, 0));
        tell("general", "Hello").await;
        assert_eq!(of_dock().await, mine(dock.app.id, "dock", "dock", "admin", true, 0));
        for _ in 0..60 {
            tell("general", "@ada hello").await;
        }
        assert_eq!(of_dock().await["mention_count"], 60);
        olga.call("channel.create", json!({"name": "more"})).await;
        there.call("channel.join", json!({"channel": "more"})).await;
        for _ in 0..60 {
            tell("more", "@ada hello").await;
        }
        assert_eq!(of_dock().await["mention_count"], 100, "it stops there");

        // Without any workspace too.
        let root = s.outside("root", true).await;
        let shown = root.call("account.show", nothing()).await;
        assert_eq!((&shown["account"]["server_admin"], &shown["workspaces"]), (&json!(true), &json!([])));
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
    }

    /// Also when the server's own list has not heard of it yet: the workspace has the last word.
    #[tokio::test]
    async fn leaves_out_where_one_is_deactivated() {
        let s = TestServer::start().await;
        let gus = s.gone("gus").await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM memberships WHERE account_id = 2").await, 1);
        s.workspace("other").await.member("gus").await;
        let shown = gus.call("account.show", nothing()).await;
        assert_eq!(shown["workspaces"].as_array().unwrap().len(), 1);
        assert_eq!(shown["workspaces"][0]["address"], "other");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.nobody(), s.owner().with_token().await, s.bot("bot").await] {
            let e = client.fails("account.show", nothing()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
        }
    }
}

/// Handles that nobody has, and how they are said again.
const NOBODY: [(&str, &str); 4] = [("nobody", "nobody"), ("@1", "1"), ("", ""), ("two words", "two words")];

mod sign_in_link {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use super::NOBODY;
    use crate::server::{Options, TestServer, nothing};
    use crate::signing_in::with_link;

    const ADMINS: &str = "Only a server admin can do this.";

    fn token(made: &Value) -> Value {
        json!({"token": made["url"].as_str().unwrap().split_once("/link#").unwrap().1})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, olga) = (s.member("ada").await, s.owner());
        let made = ada.call("account.sign_in_link", nothing()).await;
        let url = made["url"].as_str().unwrap();
        assert!(url.starts_with(&format!("http://localhost:{}/link#", s.addr.port())), "{url}");
        assert_eq!(url.split_once('#').unwrap().1.len(), 43);
        assert_eq!((&made["expires_at"], &made["handle"]), (&json!(s.clock().now().0 + 3_600_000), &json!("ada")));
        let kept = "SELECT json_array(kind, account_id, created_at, expires_at) FROM links";
        let now = s.clock().now().0;
        assert_eq!(s.ask_server(kept).await, json!(["sign_in", ada.account, now, now + 3_600_000]));

        // The server admin makes one for anybody, also for who is in no workspace of theirs. The one before is gone.
        let hers = olga.call("account.sign_in_link", json!({"account": "@Ada"})).await;
        assert_eq!(hers["handle"], "ada", "it says whose it is");
        assert_eq!(s.nobody().fails("auth.use_link", token(&made)).await.status, 404);
        let (account, _, again) = s.nobody().sign_in("auth.use_link", token(&hers)).await;
        assert_eq!((&account["handle"], again.id), (&json!("ada"), ada.id));
        // Whoever is no server admin can say who they are, too.
        let own = again.call("account.sign_in_link", json!({"account": "ada"})).await;
        assert_eq!(own["handle"], "ada");
        let root = s.outside("root", true).await;
        let own = root.call("account.sign_in_link", json!({"account": "root"})).await;
        s.nobody().sign_in("auth.use_link", token(&own)).await;
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
    }

    /// Whoever opens it is to make a passkey, so it leads to where people open moot, and not to where it was made.
    #[tokio::test]
    async fn leads_to_where_people_open_moot() {
        for (url, start) in [
            ("https://chat.example.com", "https://chat.example.com/link#"),
            ("http://192.168.1.5:8484", "http://localhost:"),
        ] {
            let s = TestServer::with(Options { url: Some(url.into()), ..Default::default() }).await;
            let made = s.owner().call("account.sign_in_link", nothing()).await;
            assert!(made["url"].as_str().unwrap().starts_with(start), "{made}");
        }
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for client in [s.nobody(), s.owner().with_token().await, s.bot("bot").await] {
            assert_eq!(client.fails("account.sign_in_link", nothing()).await.status, 401);
        }
        // Being an admin or an owner of a workspace changes nothing here.
        let other = s.workspace("other").await;
        for client in [&ada, &s.admin("ben").await, &other.owner()] {
            for handle in ["olga", "nobody", ""] {
                let e = client.fails("account.sign_in_link", json!({"account": handle})).await;
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", ADMINS));
            }
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM links").await, 0);

        // Whoever is no server admin any more, or whose session has just ended.
        let root = s.outside("root", true).await;
        root.call("account.sign_in_link", json!({"account": "ada"})).await;
        s.outside("root", false).await;
        let e = root.fails("account.sign_in_link", json!({"account": "ada"})).await;
        assert_eq!((e.status, e.message.as_str()), (403, ADMINS));
        let linked = with_link(&s, &s.nobody(), &ada).await;
        linked.call("auth.logout", nothing()).await;
        assert_eq!(linked.fails("account.sign_in_link", nothing()).await.status, 401);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        for (handle, said) in NOBODY {
            let e = olga.fails("account.sign_in_link", json!({"account": handle})).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (404, "not_found", Some("account")));
            assert_eq!(e.message, format!("There is nobody called @{said} on this server."));
        }
        // A number is somebody else in each workspace.
        for wrong in [json!({"account": 1}), json!({"account_id": 1}), json!({"user": 1})] {
            assert_eq!(olga.fails("account.sign_in_link", wrong).await.code, "invalid");
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM links").await, 0);
    }
}

mod update {
    use std::time::Duration;

    use moot_api::May;
    use moot_server::store::{self, newest_seq};
    use serde_json::json;

    use crate::ops::types;
    use crate::server::{ApiError, Options, TestServer, nothing};

    const TAKEN: &str = "That handle is taken.";

    /// In every workspace, for everybody who looks, and at once.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (other, third) = (s.workspace("other").await, s.workspace("third").await);
        let (ada, there) = (s.member("ada").await, other.member("ada").await);
        third.bot("ada-l").await;
        let (mut here, mut elsewhere) = (s.owner().events().await, other.owner().events().await);
        let mut nowhere = third.owner().events().await;
        ada.call("message.send", json!({"channel": "general", "text": "I am @ada"})).await;
        here.next("message.created").await;

        let account = ada.call("account.update", json!({"handle": " @Ada-L "})).await;
        assert_eq!((&account["handle"], &account["id"]), (&json!("ada-l"), &json!(ada.account)));
        assert_eq!(ada.call("account.show", nothing()).await["account"], account);
        let told = here.up_to_now().await;
        assert_eq!(types(&told), ["user.updated"]);
        assert_eq!(told[0]["data"]["user"]["handle"], "ada-l");
        let told = elsewhere.next("user.updated").await;
        assert_eq!((&told["data"]["user"]["id"], &told["data"]["user"]["handle"]), (&json!(there.id), &json!("ada-l")));
        // A bot has it there. She is not in it, so that has nothing to do with her.
        assert!(nowhere.up_to_now().await.is_empty());
        for client in [&ada, &there] {
            assert_eq!(client.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada-l");
        }
        assert_eq!(third.owner().call("user.show", json!({"user": "ada-l"})).await["kind"], "bot");
        // What was written stays as it was, and leads nowhere now.
        assert_eq!(ada.call("message.show", json!({"message_id": 1})).await["text"], "I am @ada");
        assert_eq!(ada.fails("user.show", json!({"user": "ada"})).await.status, 404);

        // The same once more changes nothing.
        let before = s.app.store.read(newest_seq).await.unwrap();
        assert_eq!(ada.call("account.update", json!({"handle": "ada-l"})).await, account);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before);
    }

    /// Whoever left a workspace is still shown there, under the handle that they have now.
    #[tokio::test]
    async fn where_one_was_taken_out() {
        let s = TestServer::start().await;
        let gus = s.gone("gus").await;
        gus.call("account.update", json!({"handle": "august"})).await;
        assert_eq!(s.owner().call("user.show", json!({"user": gus.id})).await["handle"], "august");
        // Without any workspace too.
        let root = s.outside("root", true).await;
        assert_eq!(root.call("account.update", json!({"handle": "roo"})).await["handle"], "roo");
    }

    fn is_taken(e: ApiError) {
        let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
        assert_eq!(got, (409, "conflict", TAKEN, Some("handle")));
    }

    /// Else what is meant for the bot goes to them: “@deploy, the key is …”.
    #[tokio::test]
    async fn a_bot_keeps_its_handle() {
        let s = TestServer::start().await;
        let (ada, gus) = (s.member("ada").await, s.gone("gus").await);
        let (stock, old) = (s.bot("stock").await, s.bot("old").await);
        s.owner().call("user.deactivate", json!({"user": old.id})).await;
        for client in [&ada, &gus, &ada.with_server_token(May::Write).await] {
            for handle in ["stock", "@Stock", "old"] {
                is_taken(client.fails("account.update", json!({"handle": handle})).await);
            }
        }
        assert_eq!(s.owner().call("user.show", json!({"user": stock.id})).await["handle"], "stock");

        // Whoever is not in that workspace does not hear of it, and has it. When they come in, the bot gives way.
        let eve = s.outside("eve", false).await;
        eve.call("account.update", json!({"handle": "stock"})).await;
        eve.call("invite.join", s.link(&s.owner().invite(nothing()).await)).await;
        assert_eq!(eve.call("client.boot", nothing()).await["me"]["user"]["handle"], "stock");
        assert_eq!(s.owner().call("user.show", json!({"user": stock.id})).await["handle"], "stock-2");
    }

    /// Else somebody else gets what was meant for her. For 30 days, and then it is free.
    #[tokio::test]
    async fn an_old_one_is_kept() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let to = |handle: &str| json!({"handle": handle});
        ada.call("account.update", to("ada-l")).await;
        is_taken(ben.fails("account.update", to("ada")).await);
        let bot = json!({"handle": "ada", "name": "Ada"});
        is_taken(s.owner().fails("user.create_bot", bot.clone()).await);
        let robot = s.bot("robot").await;
        is_taken(s.owner().fails("user.update", json!({"user": robot.id, "handle": "ada"})).await);
        let hook = json!({"kind": "incoming", "name": "Ada", "channel": "general"});
        let made = s.owner().call("webhook.create", hook).await;
        let id = made["webhook"]["user_id"].clone();
        assert_eq!(s.owner().call("user.show", json!({"user": id})).await["handle"], "ada-2");
        let token = s.owner().invite(nothing()).await;
        let new = json!({"token": token, "handle": "ada", "name": "Ada"});
        let e = s.nobody().fails("invite.start", new.clone()).await;
        assert_eq!((e.status, e.message.as_str()), (409, "That handle is taken. If it is yours, sign in."));
        // She can take it back, and then the other one is kept.
        ada.call("account.update", to("ada")).await;
        is_taken(ben.fails("account.update", to("ada-l")).await);
        ada.call("account.update", to("ada-l")).await;

        s.clock().advance(Duration::from_secs(30 * 86_400 - 1));
        let ben = ben.with_session().await;
        is_taken(ben.fails("account.update", to("ada")).await);
        s.clock().advance(Duration::from_secs(1));
        ben.call("account.update", to("ada")).await;
        let kept = "SELECT json_group_array(handle ORDER BY handle) FROM old_handles";
        assert_eq!(s.ask_server(kept).await, json!(["ben"]));
        s.clock().advance(Duration::from_secs(30 * 86_400));
        let now = s.clock().now();
        s.server.accounts.write(move |tx, _| store::clean_up_accounts(tx, now)).await.unwrap();
        assert_eq!(s.ask_server(kept).await, json!([]));
    }

    /// Else somebody collects them, and nobody else can have one.
    #[tokio::test]
    async fn the_sixth_change() {
        let s = TestServer::with(Options { now: Some(1_796_299_200_000), ..Default::default() }).await;
        let ada = s.member("ada").await;
        let to = |handle: &str| json!({"handle": handle});
        for n in 1..=5 {
            ada.call("account.update", to(&format!("ada-{n}"))).await;
            s.clock().advance(Duration::from_secs(86_400));
        }
        let refused = async || {
            let e = ada.fails("account.update", to("ada-6")).await;
            // 3 December, and 30 days.
            let text =
                "You changed your handle 5 times this month. Take an old one back, or wait until 2 January 2027.";
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (409, "conflict", text, Some("handle")));
        };
        refused().await;
        // The same one again is no change, and an old one makes no new one.
        ada.call("account.update", to("ada-5")).await;
        ada.call("account.update", to("ada-2")).await;
        refused().await;
        assert_eq!(ada.call("account.show", nothing()).await["account"]["handle"], "ada-2");
        s.clock().advance(Duration::from_secs(25 * 86_400));
        ada.with_session().await.call("account.update", to("ada-6")).await;
    }

    #[tokio::test]
    async fn two_people_who_want_the_same() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let ask = |client: &crate::server::Client| {
            let request = client.request(axum::http::Method::POST, "/api/v1/account.update");
            let (client, request) = (client.clone(), request.json(&json!({"handle": "captain"})));
            async move { client.raw(request).await.status().as_u16() }
        };
        let (one, two) = tokio::join!(ask(&ada), ask(&ben));
        assert_eq!([one.min(two), one.max(two)], [200, 409]);
        let people = s.owner().call("user.list", nothing()).await;
        let captains = people["items"].as_array().unwrap().iter().filter(|one| one["handle"] == "captain").count();
        assert_eq!(captains, 1);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        // Also when the other one is in no workspace of hers: it is one handle for the whole server.
        s.workspace("other").await.member("ben").await;
        let mut events = ada.events().await;
        for taken in ["olga", "ben", "@Ben"] {
            is_taken(ada.fails("account.update", json!({"handle": taken})).await);
        }
        for client in [s.nobody(), ada.with_token().await, s.bot("bot").await] {
            assert_eq!(client.fails("account.update", json!({"handle": "new"})).await.status, 401);
        }
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for wrong in ["", "  ", "a b", "ada!", "1234", &"a".repeat(33)] {
            let e = ada.fails("account.update", json!({"handle": wrong})).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some("handle")), "{wrong}");
        }
        for wrong in [nothing(), json!({"handle": 1}), json!({"handle": "new", "name": "Ada"})] {
            assert_eq!(ada.fails("account.update", wrong).await.code, "invalid");
        }
        assert_eq!(ada.call("account.show", nothing()).await["account"]["handle"], "ada");
    }
}

mod list {
    use std::time::Duration;

    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let (olga, ada, gus) = (s.owner(), s.member("ada").await, s.gone("gus").await);
        other.member("ada").await;
        s.bot("bot").await;
        s.clock().advance(Duration::from_secs(3601));
        ada.with_session().await;
        ada.call("account.show", nothing()).await;
        gus.call("auth.logout", nothing()).await;
        let list = olga.call("account.list", nothing()).await;
        assert_eq!(
            (&list["limit"], &list["truncated"], &list["next_cursor"]),
            (&json!(200), &json!(false), &json!(null))
        );
        let items: Vec<_> = list["items"].as_array().unwrap().iter().collect();
        let handles: Vec<_> = items.iter().map(|one| one["handle"].as_str().unwrap()).collect();
        // Everybody with an account, and no bot.
        assert_eq!(handles, ["olga", "olga-other", "ada", "gus"]);
        // Their account and two things more, and nothing else of anybody: no session, no link, no passkey.
        let mut expected = ada.call("account.show", nothing()).await["account"].clone();
        expected["workspace_addresses"] = json!(["other", "test"]);
        expected["last_used_at"] = json!(s.clock().now());
        assert_eq!(items[2], &expected);
        // Taken out of the one they were in, and signed in nowhere.
        assert_eq!(items[3]["last_used_at"], json!(null));

        // In pages.
        let first = olga.call("account.list", json!({"limit": 3})).await;
        assert_eq!((&first["count"], &first["truncated"]), (&json!(3), &json!(true)));
        let next = olga.call("account.list", json!({"limit": 3, "cursor": first["next_cursor"]})).await;
        assert_eq!((&next["items"][0]["handle"], &next["next_cursor"]), (&json!("gus"), &json!(null)));
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        for client in [s.member("ada").await, s.admin("ben").await, other.owner()] {
            let e = client.fails("account.list", nothing()).await;
            assert_eq!((e.status, e.message.as_str()), (403, "Only a server admin can do this."));
        }
        for client in [s.nobody(), s.owner().with_token().await] {
            assert_eq!(client.fails("account.list", nothing()).await.status, 401);
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for (wrong, field) in [
            (json!({"limit": 0}), Some("limit")),
            (json!({"cursor": "x"}), Some("cursor")),
            (json!({"cursor": "-1"}), Some("cursor")),
            (json!({"limit": "2"}), Some("limit")),
            (json!({"query": "ada"}), Some("query")),
        ] {
            let e = s.owner().fails("account.list", wrong).await;
            assert_eq!((e.status, e.field.as_deref()), (400, field));
        }
        let most: Value = s.owner().call("account.list", json!({"limit": 5000})).await;
        assert_eq!(most["limit"], 1000);
    }
}

mod set_admin {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use super::NOBODY;
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (olga, ada) = (s.owner(), s.member("ada").await);
        let set = |server_admin: bool| json!({"account": "ada", "server_admin": server_admin});
        let made = olga.call("account.set_admin", set(true)).await;
        assert_eq!((&made["handle"], &made["server_admin"]), (&json!("ada"), &json!(true)));
        // From the next thing that they ask on, in the session that they have.
        ada.call("account.list", nothing()).await;
        assert_eq!(ada.call("account.show", nothing()).await["account"], made);
        // It says nothing about a workspace.
        assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["role"], "member");
        assert_eq!(olga.call("account.set_admin", set(true)).await, made);

        let taken = olga.call("account.set_admin", set(false)).await;
        assert_eq!(taken["server_admin"], false);
        assert_eq!(ada.fails("account.list", nothing()).await.status, 403);
        // Their session goes on.
        ada.call("client.boot", nothing()).await;
        // One can take it away from oneself, when there is another.
        olga.call("account.set_admin", set(true)).await;
        olga.call("account.set_admin", json!({"account": "@olga", "server_admin": false})).await;
        assert_eq!(olga.fails("account.list", nothing()).await.status, 403);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let (olga, ada) = (s.owner(), s.member("ada").await);
        // Nobody could ever make another one.
        let e = olga.fails("account.set_admin", json!({"account": "@olga", "server_admin": false})).await;
        let last = (409, "conflict", "Make someone else a server admin first.");
        assert_eq!((e.status, e.code.as_str(), e.message.as_str()), last);
        let other = s.workspace("other").await;
        for client in [&ada, &s.admin("ben").await, &other.owner()] {
            for id in ["ada", "ben", "olga-other", "nobody"] {
                let e = client.fails("account.set_admin", json!({"account": id, "server_admin": true})).await;
                assert_eq!((e.status, e.message.as_str()), (403, "Only a server admin can do this."));
            }
        }
        for client in [s.nobody(), olga.with_token().await] {
            let input = json!({"account": "ada", "server_admin": true});
            assert_eq!(client.fails("account.set_admin", input).await.status, 401);
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts WHERE server_admin").await, 1);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for (handle, said) in NOBODY {
            let e = s.owner().fails("account.set_admin", json!({"account": handle, "server_admin": true})).await;
            assert_eq!((e.status, e.field.as_deref()), (404, Some("account")));
            assert_eq!(e.message, format!("There is nobody called @{said} on this server."));
        }
        for wrong in [
            nothing(),
            json!({"account": "olga"}),
            json!({"account": 1, "server_admin": true}),
            json!({"account_id": 1, "server_admin": true}),
            json!({"account": "olga", "server_admin": "yes"}),
        ] {
            assert_eq!(s.owner().fails("account.set_admin", wrong).await.code, "invalid");
        }
    }
}

mod create_token {
    use moot_api::May;
    use moot_server::auth;
    use serde_json::json;

    use crate::ops::is;
    use crate::server::{Client, Options, TestServer, nothing};
    use crate::signing_in::{another, says_yes};

    /// Whoever has this secret, and nothing else.
    fn program(client: &Client, secret: &str) -> Client {
        client.clone().without("cookie").with("authorization", &format!("Bearer {secret}"))
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        // Everybody with an account, also who is in no workspace.
        for person in [s.member("ada").await, s.outside("eve", false).await] {
            let made = person.call("account.create_token", json!({"name": "  my   laptop "})).await;
            let token = json!({
                "id": made["token"]["id"], "name": "my laptop", "may": "write", "manage_until": null,
                "created_at": s.clock().now().0, "last_used_at": null, "current": false,
            });
            assert_eq!(made["token"], token);
            let program = program(&person, made["secret"].as_str().unwrap());
            assert_eq!(program.call("account.show", nothing()).await["account"]["id"], person.account);
            assert_eq!(person.call("account.list_tokens", nothing()).await["count"], 1);
        }
        let input = json!({"name": "agent", "may": "manage", "manage_days": 30});
        let made = s.owner().call("account.create_token", input).await;
        assert_eq!(made["token"]["manage_until"], s.clock().now().0 + 30 * 86_400_000);
        let hash = auth::hash(made["secret"].as_str().unwrap()).map(|b| format!("{b:02X}")).concat();
        assert_eq!(s.ask_server("SELECT json_array(hex(hash)) FROM tokens WHERE id = 3").await, json!([hash]));
    }

    /// The days are over: then it writes, and says so.
    #[tokio::test]
    async fn the_days() {
        let s = TestServer::start().await;
        let made = s.owner().call("account.create_token", json!({"name": "agent", "may": "manage"})).await;
        let agent = program(&s.owner(), made["secret"].as_str().unwrap());
        agent.call("account.list", nothing()).await;
        s.clock().advance(std::time::Duration::from_secs(7 * 86_400));
        let page = format!("http://localhost:{}/account/tokens", s.addr.port());
        let text = format!("This token may not do that. Make one that can: {page}");
        is(agent.fails("account.list", nothing()).await, 403, &text);
        let shown = agent.call("account.list_tokens", nothing()).await["items"][0].clone();
        assert_eq!((&shown["may"], &shown["manage_until"]), (&json!("write"), &json!(null)));
        agent.call("account.update", json!({"handle": "olga-k"})).await;
    }

    /// A program that makes another one: a person says yes, and it gets the secret.
    #[tokio::test]
    async fn asked_for_by_a_program() {
        let s = TestServer::with(Options { now: Some(1_796_299_200_000), ..Default::default() }).await;
        let (key, _, ada) = another(&s.member("ada").await, "Mine").await;
        let program = ada.with_server_token(May::Manage).await;
        let mut input = json!({"name": "agent", "may": "manage", "manage_days": 2});
        let asked = program.needs_a_yes("account.create_token", input.clone()).await;
        assert_eq!(asked["about"]["lines"], json!(["“agent”, for @ada, may manage until 5 December"]));
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM tokens").await, 1);
        says_yes(&ada, &key, &asked).await;
        input["question"] = asked["question"].clone();
        let made = program.call("account.create_token", input).await;
        assert!(made["secret"].as_str().unwrap().starts_with("moot_server_"), "{made}");
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM tokens").await, 2);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for client in [s.nobody(), ada.with_token_that(May::Manage).await, s.bot("bot").await] {
            is(client.fails("account.create_token", json!({"name": "laptop"})).await, 401, "Sign in to go on.");
        }
        for n in 1..=10 {
            ada.call("account.create_token", json!({"name": format!("Number {n}")})).await;
        }
        let e = ada.fails("account.create_token", json!({"name": "laptop"})).await;
        assert_eq!(e.code, "conflict");
        is(e, 409, "There are already 10 tokens. Revoke one first.");
        s.member("ben").await.call("account.create_token", json!({"name": "his"})).await;
        ada.call("account.revoke_token", json!({"token_id": 1})).await;
        ada.call("account.create_token", json!({"name": "laptop"})).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for (wrong, field) in [
            (nothing(), "name"),
            (json!({"name": " \u{200b}"}), "name"),
            (json!({"name": "x", "may": "admin"}), "may"),
            (json!({"name": "x", "manage_days": 3}), "manage_days"),
            (json!({"name": "x", "may": "manage", "manage_days": 0}), "manage_days"),
            (json!({"name": "x", "may": "manage", "manage_days": 91}), "manage_days"),
            (json!({"name": "x", "user": "bot"}), "user"),
        ] {
            let e = s.owner().fails("account.create_token", wrong.clone()).await;
            assert_eq!((e.status, e.field.as_deref()), (400, Some(field)), "{wrong}");
        }
        let e = s.owner().fails("account.create_token", json!({"name": "x", "question": "nothing"})).await;
        assert_eq!((e.status, e.field.as_deref()), (410, Some("question")));
    }
}

mod list_tokens {
    use moot_api::May;
    use serde_json::json;

    use crate::ops::is;
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let empty = json!({"items": [], "count": 0, "limit": 10, "truncated": false, "next_cursor": null});
        assert_eq!(ada.call("account.list_tokens", nothing()).await, empty);
        ada.with_server_token(May::Manage).await;
        let reads = ada.with_server_token(May::Read).await;
        ben.with_server_token(May::Write).await;
        // Her own only, the oldest first, and which one asks. The use is noted once it has its answer.
        let item = |id: i64, may: &str, used: Option<i64>, current: bool| {
            let now = s.clock().now().0;
            let until = (may == "manage").then_some(now + 7 * 86_400_000);
            json!({
                "id": id, "name": "a test", "may": may, "manage_until": until, "created_at": now, "last_used_at": used,
                "current": current,
            })
        };
        let now = s.clock().now().0;
        let list = reads.call("account.list_tokens", nothing()).await;
        assert_eq!(list["items"], json!([item(1, "manage", None, false), item(2, "read", None, true)]));
        let list = ada.call("account.list_tokens", nothing()).await;
        assert_eq!(list["items"], json!([item(1, "manage", None, false), item(2, "read", Some(now), false)]));
        // Those of the workspace are none of these.
        ada.with_token().await;
        assert_eq!(ada.call("account.list_tokens", nothing()).await["count"], 2);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.nobody(), s.owner().with_token().await, s.bot("bot").await] {
            is(client.fails("account.list_tokens", nothing()).await, 401, "Sign in to go on.");
        }
    }
}

mod revoke_token {
    use moot_api::May;
    use rmcp::model::CallToolRequestParams;
    use serde_json::json;

    use crate::mcp;
    use crate::ops::is;
    use crate::server::{TestServer, nothing};

    const NONE: &str = "That token doesn’t exist.";

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (one, two) = (ada.with_server_token(May::Read).await, ada.with_server_token(May::Read).await);
        let tools = mcp::connect_to(&one, "/mcp").await;
        tools.call_tool(CallToolRequestParams::new("account_show")).await.unwrap();
        assert_eq!(ada.call("account.revoke_token", json!({"token_id": 1})).await, nothing());
        assert_eq!(one.fails("account.show", nothing()).await.status, 401);
        assert!(tools.call_tool(CallToolRequestParams::new("account_show")).await.is_err(), "MCP still lets it in");
        two.call("account.show", nothing()).await;
        is(ada.fails("account.revoke_token", json!({"token_id": 1})).await, 404, NONE);
    }

    /// Whatever it may do, and it need not know its id.
    #[tokio::test]
    async fn itself() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for may in [May::Read, May::Write, May::Manage] {
            for by_id in [false, true] {
                let program = ada.with_server_token(may).await;
                let all = program.call("account.list_tokens", nothing()).await["items"].clone();
                let input = if by_id { json!({"token_id": all[0]["id"]}) } else { nothing() };
                let lines = [
                    "“a test”, of @ada, last used in the last hour".to_string(),
                    "This is the one that you are using.".into(),
                ];
                assert_eq!(program.asks("account.revoke_token", input.clone()).await["lines"], json!(lines));
                assert_eq!(program.call("account.revoke_token", input).await, nothing());
                assert_eq!(program.fails("account.show", nothing()).await.status, 401);
            }
        }
        // And no other one, unless it may manage.
        let (reads, manages) = (ada.with_server_token(May::Read).await, ada.with_server_token(May::Manage).await);
        ada.with_server_token(May::Read).await;
        // None of the six revoked ids can name a new token in the action history.
        let all = ada.call("account.list_tokens", nothing()).await;
        let ids = all["items"].as_array().unwrap().iter().map(|one| one["id"].as_i64().unwrap());
        assert!(ids.clone().all(|id| id > 6));
        let last = json!({"token_id": ids.max().unwrap()});
        crate::ops::needs_another_key(reads.fails("account.revoke_token", last.clone()).await);
        assert_eq!(
            manages.asks("account.revoke_token", last.clone()).await["lines"],
            json!(["“a test”, of @ada, never used"])
        );
        manages.call("account.revoke_token", last).await;
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let hers = ada.with_server_token(May::Read).await;
        let input = json!({"token_id": 1});
        for client in [s.nobody(), ada.with_token_that(May::Manage).await] {
            is(client.fails("account.revoke_token", input.clone()).await, 401, "Sign in to go on.");
        }
        // A server admin neither: it is nobody else’s.
        for client in [&ben, &s.owner(), &ben.with_server_token(May::Manage).await] {
            is(client.fails("account.revoke_token", input.clone()).await, 404, NONE);
        }
        hers.call("account.show", nothing()).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        // A browser has none.
        let e = s.owner().fails("account.revoke_token", nothing()).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("token_id")));
        for wrong in [json!({"token_id": "1"}), json!({"token_id": 1, "x": 1})] {
            assert_eq!(s.owner().fails("account.revoke_token", wrong).await.code, "invalid");
        }
    }
}
