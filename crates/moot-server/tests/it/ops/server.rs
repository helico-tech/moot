mod info {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{Options, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let version = env!("CARGO_PKG_VERSION");
        let s = TestServer::with(Options { empty: true, ..Default::default() }).await;
        let info = s.nobody().call("server.info", nothing()).await;
        assert_eq!(
            info,
            json!({"version": version, "needs_setup": true, "open_url": null, "provider": null, "demo": null})
        );

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for caller in [&s.nobody(), &ada] {
            let info = caller.call("server.info", nothing()).await;
            assert_eq!(
                info,
                json!({"version": version, "needs_setup": false, "open_url": null, "provider": null, "demo": null})
            );
        }
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");

        // A web app that is open sees in the next ping that the server is another version.
        let ping = ada.stream("").await.next("ping").await;
        assert_eq!(ping["data"]["version"], version);
    }
}

mod check {
    use crate::server::{TestServer, nothing};
    use moot_api::May;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let host = s.outside("host", true).await.with_server_token(May::Manage).await;
        let check = host.call("server.check", nothing()).await;
        assert_eq!(check["version"], env!("CARGO_PKG_VERSION"));
        assert!(check["report"].as_str().unwrap().contains("Server database:"));
        assert_eq!(check["workspaces"][0]["id"], s.app.id);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let owner = s.owner();
        for client in [s.member("ada").await, s.admin("ben").await, owner.with_server_token(May::Write).await] {
            assert_eq!(client.fails("server.check", nothing()).await.status, 403);
        }
        assert_eq!(s.nobody().fails("server.check", nothing()).await.status, 401);
    }
}

mod list_actions {
    use crate::server::{TestServer, nothing};
    use moot_api::May;
    use moot_server::store;
    use serde_json::json;
    use std::time::Duration;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (owner, ada) = (s.owner(), s.member("ada").await);
        let program = owner.with_server_token(May::Manage).await;
        program.call("workspace.create", json!({"name":"Dock", "address":"dock"})).await;
        owner.call("account.set_admin", json!({"account":"ada", "server_admin":true})).await;
        ada.call("account.sign_in_link", json!({"account":"olga"})).await;
        let page = program.call("server.list_actions", json!({"limit":1, "user":"@olga"})).await;
        let from_top = json!({"limit":1, "user":"@olga", "cursor":i64::MAX.to_string()});
        assert_eq!(program.call("server.list_actions", from_top).await, page);
        assert_eq!(page["items"][0]["role"], "server_admin");
        assert_eq!(page["count"], 1);
        let next = owner.call("server.list_actions", json!({"user":owner.account, "cursor":page["next_cursor"]})).await;
        let action = &next["items"][0];
        assert_eq!(action["op"], "workspace.create");
        assert_eq!(action["key"], "token");
        assert_eq!(action["token_id"], 1);
        assert!(action["sentence"].as_str().unwrap().contains("with the token “a test”"));
        assert!(next["next_cursor"].is_null());
        // A later token must not give a new name to a previous action.
        owner.call("account.revoke_token", json!({"token_id": 1})).await;
        let new = owner.with_server_token(May::Manage).await;
        let again = new.call("server.list_actions", json!({"cursor": page["next_cursor"]})).await;
        assert!(again["items"][0]["sentence"].as_str().unwrap().ends_with("with the token 1."));
        assert_eq!(
            owner.call("account.show", nothing()).await["sign_in_links"],
            json!([{"at":s.clock().now(),"by_id":ada.account,"by_name":"ada"}])
        );
        // A restart can leave old rows on disk until the next clean-up.
        s.clock().advance(Duration::from_secs(365 * 86_400));
        let viewer = owner.with_session().await;
        assert_eq!(viewer.call("server.list_actions", nothing()).await["count"], 3);
        s.clock().advance(Duration::from_millis(1));
        assert_eq!(viewer.call("server.list_actions", nothing()).await["count"], 0);
        assert_eq!(viewer.call("account.show", nothing()).await["sign_in_links"], json!([]));
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM actions").await, 3);
        let old = s.clock().now();
        s.server.accounts.write(move |tx, _| store::clean_up_accounts(tx, old)).await.unwrap();
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM actions").await, 0);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for caller in [s.admin("ben").await, s.owner().with_server_token(May::Write).await] {
            assert_eq!(caller.fails("server.list_actions", nothing()).await.status, 403);
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for input in [json!({"limit":0}), json!({"cursor":"no"})] {
            assert_eq!(s.owner().fails("server.list_actions", input).await.status, 400);
        }
        assert_eq!(s.owner().fails("server.list_actions", json!({"user":"nobody"})).await.status, 404);
    }
}

mod list_problems {
    use axum::http::Method;
    use moot_api::May;
    use serde_json::json;

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = crate::numbers::server().await;
        let member = s.member("ada").await;
        let host = s.outside("host", true).await.with_server_token(May::Manage).await;
        s.app
            .store
            .write(|tx, _| Ok(tx.execute_batch("ALTER TABLE messages RENAME COLUMN text TO lost")?))
            .await
            .unwrap();
        let request = member.request(Method::POST, "/test/api/v1/message.list").json(&json!({"channel":"general"}));
        let res = member.raw(request).await;
        assert_eq!(res.status(), 500);
        let number = res.headers()["x-request-id"].to_str().unwrap();
        let page = host.call("server.list_problems", json!({"request":number})).await;
        assert_eq!(page["count"], 1, "{page}");
        let problem = &page["items"][0];
        assert_eq!(problem["event"], "http.failed");
        assert_eq!(problem["level"], "error");
        let line = problem["line"].as_str().unwrap();
        assert!(line.contains("no such column"), "{line}");
        if s.dir().join("postgres.instance").exists() {
            assert!(line.contains(r#"cause="Postgres: no such column""#) && line.contains("op=message.list"), "{line}");
            assert!(!line.contains("SQLite") && !line.contains("SELECT"), "{line}");
        }
        assert!(problem["requests"].as_array().unwrap().contains(&json!(number)));
        assert!(problem["first_at"].as_i64().unwrap() <= problem["last_at"].as_i64().unwrap());
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.member("ada").await, s.admin("ben").await, s.owner().with_server_token(May::Write).await] {
            assert_eq!(client.fails("server.list_problems", nothing()).await.status, 403);
        }
        assert_eq!(s.nobody().fails("server.list_problems", nothing()).await.status, 401);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for input in [json!({"limit":0}), json!({"cursor":"no"}), json!({"request":"wrong"})] {
            assert_eq!(s.owner().fails("server.list_problems", input).await.status, 400);
        }
    }
}

mod set_log {
    use moot_api::May;
    use serde_json::json;

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let host = s.outside("host", true).await.with_server_token(May::Manage).await;
        let on = host.call("server.set_log", json!({"log":"debug", "slow":"2s", "for":"24h"})).await;
        assert_eq!(on["expires_at"], s.clock().now().0 + 86_400_000);
        assert_eq!(on["by_id"], host.account);
        assert_eq!(on["slow"], "1s");
        assert_eq!(on["log"], "debug");
        let off = host.call("server.set_log", nothing()).await;
        assert!(off["by_id"].is_null() && off["expires_at"].is_null());
        assert_eq!(host.call("server.list_actions", nothing()).await["count"], 2);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.member("ada").await, s.admin("ben").await, s.owner().with_server_token(May::Write).await] {
            assert_eq!(client.fails("server.set_log", json!({"log":"debug"})).await.status, 403);
        }
        assert_eq!(s.nobody().fails("server.set_log", nothing()).await.status, 401);
        assert_eq!(s.owner().call("server.list_actions", nothing()).await["count"], 0);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let host = s.owner();
        for input in [
            json!({"log":"not_a_part=debug"}),
            json!({"log":"trace"}),
            json!({"slow":"0ms"}),
            json!({"slow":"1h"}),
            json!({"for":"5m"}),
            json!({"log":"debug", "for":"0m"}),
            json!({"log":"debug", "for":"1s"}),
            json!({"log":"debug", "for":"1441m"}),
            json!({"log":"debug", "for":"9999999999999999999999h"}),
        ] {
            assert_eq!(host.fails("server.set_log", input).await.status, 400);
        }
        assert_eq!(host.call("server.list_actions", nothing()).await["count"], 0);
    }
}
