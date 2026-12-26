mod show {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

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
        let list =
            |items: Value| json!({"items": items, "count": 2, "limit": 1000, "truncated": false, "next_cursor": null});
        assert_eq!(
            shown,
            json!({
                "account": {
                    "id": ada.account, "handle": "ada", "name": "ada", "server_admin": false,
                    "created_at": s.clock().now(),
                },
                "workspaces": list(json!([
                    mine(dock.app.id, "dock", "dock", "admin", false, 0),
                    mine(1, "test", "Test", "member", false, 0),
                ])),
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
        let of_dock = async || ada.call("account.show", nothing()).await["workspaces"]["items"][0].clone();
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
        assert_eq!((&shown["account"]["server_admin"], &shown["workspaces"]["count"]), (&json!(true), &json!(0)));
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
        assert_eq!(
            (&shown["workspaces"]["count"], &shown["workspaces"]["items"][0]["address"]),
            (&json!(1), &json!("other"))
        );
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

mod sign_in_link {
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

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
        assert_eq!(made["expires_at"], s.clock().now().0 + 3_600_000);
        let kept = "SELECT json_array(kind, account_id, created_at, expires_at) FROM links";
        let now = s.clock().now().0;
        assert_eq!(s.ask_server(kept).await, json!(["sign_in", ada.account, now, now + 3_600_000]));

        // The server admin makes one for anybody, also for who is in no workspace of theirs. The one before is gone.
        let hers = olga.call("account.sign_in_link", json!({"account_id": ada.account})).await;
        assert_eq!(s.nobody().fails("auth.use_link", token(&made)).await.status, 404);
        let (account, _, again) = s.nobody().sign_in("auth.use_link", token(&hers)).await;
        assert_eq!((&account["handle"], again.id), (&json!("ada"), ada.id));
        let root = s.outside("root", true).await;
        let own = root.call("account.sign_in_link", json!({"account_id": root.account})).await;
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
            for id in [s.owner().account, 999] {
                let e = client.fails("account.sign_in_link", json!({"account_id": id})).await;
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", ADMINS));
            }
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM links").await, 0);

        // Whoever is no server admin any more, or whose session has just ended.
        let root = s.outside("root", true).await;
        root.call("account.sign_in_link", json!({"account_id": ada.account})).await;
        s.outside("root", false).await;
        let e = root.fails("account.sign_in_link", json!({"account_id": ada.account})).await;
        assert_eq!((e.status, e.message.as_str()), (403, ADMINS));
        let linked = with_link(&s, &s.nobody(), &ada).await;
        linked.call("auth.logout", nothing()).await;
        assert_eq!(linked.fails("account.sign_in_link", nothing()).await.status, 401);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        for id in [0, -1, 999] {
            let e = olga.fails("account.sign_in_link", json!({"account_id": id})).await;
            assert_eq!(
                (e.status, e.code.as_str(), e.message.as_str()),
                (404, "not_found", "There is no such account.")
            );
        }
        for wrong in [json!({"account_id": "olga"}), json!({"user": 1})] {
            assert_eq!(olga.fails("account.sign_in_link", wrong).await.code, "invalid");
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM links").await, 0);
    }
}
