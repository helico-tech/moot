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
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::ops::types;
    use crate::server::{TestServer, nothing};

    const TAKEN: &str = "That handle is taken.";

    /// In every workspace, for everybody who looks, and at once.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (other, third) = (s.workspace("other").await, s.workspace("third").await);
        let (ada, there) = (s.member("ada").await, other.member("ada").await);
        s.bot("ada-l").await;
        third.bot("ada-l").await;
        let (mut here, mut elsewhere) = (s.owner().events().await, other.owner().events().await);
        let mut nowhere = third.owner().events().await;
        ada.call("message.send", json!({"channel": "general", "text": "I am @ada"})).await;
        here.next("message.created").await;

        let account = ada.call("account.update", json!({"handle": " @Ada-L "})).await;
        assert_eq!((&account["handle"], &account["id"]), (&json!("ada-l"), &json!(ada.account)));
        assert_eq!(ada.call("account.show", nothing()).await["account"], account);
        // The bot that has it gives way, where she is. Where she is not, it has nothing to do with her.
        let told = here.up_to_now().await;
        assert_eq!(types(&told), ["user.updated"; 2]);
        let mut handles: Vec<_> = told.iter().map(|e| e["data"]["user"]["handle"].as_str().unwrap()).collect();
        handles.sort_unstable();
        assert_eq!(handles, ["ada-l", "ada-l-2"]);
        let told = elsewhere.next("user.updated").await;
        assert_eq!((&told["data"]["user"]["id"], &told["data"]["user"]["handle"]), (&json!(there.id), &json!("ada-l")));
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
        assert_eq!(root.call("account.update", json!({"handle": "gus"})).await["handle"], "gus");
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
            let e = ada.fails("account.update", json!({"handle": taken})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (409, "conflict", TAKEN, Some("handle")));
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
