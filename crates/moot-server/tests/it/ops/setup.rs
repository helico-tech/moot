/// What the first person types.
fn input(token: &str) -> serde_json::Value {
    serde_json::json!({
        "token": token, "workspace_name": " Harbour  Bikes ", "workspace_address": " Harbour-Bikes ", "handle": "@Mia",
        "name": "Mia Larsen",
    })
}

async fn empty() -> crate::server::TestServer {
    crate::server::TestServer::with(crate::server::Options { empty: true, ..Default::default() }).await
}

mod start {
    use serde_json::{Value, json};

    use super::{empty, input};
    use crate::server::nothing;

    #[tokio::test]
    async fn works() {
        let s = empty().await;
        let token = s.setup_token().await;
        let start = s.nobody().call("setup.start", input(&token)).await;
        let user = &start["options"]["publicKey"]["user"];
        assert_eq!((&user["name"], &user["displayName"]), (&json!("mia"), &json!("Mia Larsen")));
        assert_eq!(start["options"]["publicKey"]["excludeCredentials"], json!([]));
        // Until the finish there is nothing.
        assert_eq!(s.nobody().call("server.info", nothing()).await["needs_setup"], true);
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM links").await, 1);
        s.nobody().call("setup.start", input(&token)).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = empty().await;
        s.setup_token().await;
        // With a wrong token: what gets as far as that is good input.
        let with = |field: &str, value: Value| {
            let mut input = input("nothing");
            input[field] = value;
            input
        };
        let (long, longer) = ("é".repeat(80), "é".repeat(81));
        for (field, value) in [
            ("workspace_name", &long),
            ("name", &long),
            ("handle", &"a".repeat(32)),
            ("workspace_address", &"a".repeat(32)),
        ] {
            let e = s.nobody().fails("setup.start", with(field, json!(value))).await;
            assert_eq!((e.status, e.message.as_str()), (404, "This setup link doesn’t work."), "{field}: {value}");
        }
        for (field, value, message) in [
            ("workspace_name", "", "Enter a name."),
            ("workspace_name", &longer, "Use at most 80 characters."),
            ("workspace_address", "api", "moot needs this address itself. Choose another."),
            ("name", "", "Enter a name."),
            ("handle", "@", "Enter a handle."),
        ] {
            let e = s.nobody().fails("setup.start", with(field, json!(value))).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some(field)));
        }
        for wrong in [nothing(), with("password", json!("ten or more")), with("name", json!(null))] {
            assert_eq!(s.nobody().fails("setup.start", wrong).await.code, "invalid");
        }
    }
}

mod finish {
    use axum::http::Method;
    use serde_json::{Value, json};
    use tokio::join;

    use super::{empty, input};
    use crate::passkey::Passkey;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::{DID_NOT_WORK, TOO_LATE, origin, sign_in};

    async fn finish(s: &TestServer, start: Value) -> (Passkey, Value) {
        let start = s.nobody().call("setup.start", start).await;
        let (key, credential) = Passkey::make(&start, &origin(&s.nobody()));
        (key, json!({"attempt": start["attempt"], "credential": credential}))
    }

    #[tokio::test]
    async fn works() {
        let s = empty().await;
        let token = s.setup_token().await;
        let (key, input_) = finish(&s, input(&token)).await;
        let (done, _, mia) = s.nobody().sign_in("setup.finish", input_).await;
        let now = s.clock().now();
        assert_eq!(
            done,
            json!({
                "account": {"id": 1, "handle": "mia", "name": "Mia Larsen", "server_admin": true, "created_at": now},
                "workspace": {
                    "id": 1, "address": "harbour-bikes", "name": "Harbour Bikes", "role": "owner", "unread": false,
                    "mention_count": 0,
                },
            })
        );
        assert_eq!(mia.call("client.boot", nothing()).await["seq"], 5);
        let shown = mia.call("passkey.list", nothing()).await["items"][0].clone();
        assert_eq!((&shown["name"], &shown["current"]), (&json!("Passkey"), &json!(true)));
        let kept = "SELECT json_array(password_hash, (SELECT count(*) FROM links), (SELECT count(*) FROM sessions))
                    FROM accounts";
        assert_eq!(s.ask_server(kept).await, json!([null, 0, 1]));
        assert_eq!(sign_in(&s.nobody(), &key).await.account, 1);
        // Said before anything about the link, which is used up.
        for token in [&token, "nothing"] {
            let e = s.nobody().fails("setup.start", input(token)).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", "moot is already set up."));
        }
        // An account without a password is one that no password opens.
        let login = json!({"handle": "mia", "password": "ten or more"});
        assert_eq!(s.nobody().fails("auth.login", login).await.status, 401);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = empty().await;
        let old = s.setup_token().await;
        let (_, late) = finish(&s, input(&old)).await;
        let token = s.setup_token().await;
        // The link was replaced since.
        let e = s.nobody().fails("setup.finish", late).await;
        assert_eq!((e.status, e.message.as_str()), (404, "This setup link doesn’t work."));
        let (_, mut wrong) = finish(&s, input(&token)).await;
        wrong["credential"]["response"]["clientDataJSON"] = json!("e30");
        assert_eq!(s.nobody().fails("setup.finish", wrong.clone()).await.message, DID_NOT_WORK);
        assert_eq!(s.nobody().fails("setup.finish", wrong).await.message, TOO_LATE);
        for wrong in [nothing(), json!({"attempt": "x"}), json!({"attempt": "x", "credential": {}, "name": "x"})] {
            assert_eq!(s.nobody().fails("setup.finish", wrong).await.code, "invalid");
        }
        assert_eq!(s.nobody().call("server.info", nothing()).await["needs_setup"], true);
        // And the link still works.
        s.nobody().sign_in("setup.finish", finish(&s, input(&token)).await.1).await;
    }

    #[tokio::test]
    async fn two_at_once_make_one_account_and_one_workspace() {
        let s = empty().await;
        let token = s.setup_token().await;
        let with = |handle: &str| {
            let mut input = input(&token);
            input["handle"] = json!(handle);
            input["workspace_address"] = json!(handle);
            input
        };
        let ((_, mia), (_, tom)) = (finish(&s, with("mia")).await, finish(&s, with("tom")).await);
        let call = async |input: Value| {
            let nobody = s.nobody();
            nobody.raw(nobody.request(Method::POST, "/api/v1/setup.finish").json(&input)).await.status().as_u16()
        };
        let (one, two) = join!(call(mia), call(tom));
        assert_eq!((one.min(two), one.max(two)), (200, 409));
        let made = "SELECT json_array((SELECT count(*) FROM accounts), (SELECT count(*) FROM workspaces),
                                      (SELECT count(*) FROM passkeys), count(*)) FROM sessions";
        assert_eq!(s.ask_server(made).await, json!([1, 1, 1, 1]));
        assert_eq!(std::fs::read_dir(s.dir().join("workspaces")).unwrap().count(), 1);
    }
}

mod complete {
    use std::time::Duration;

    use serde_json::{Value, json};
    use tokio::join;
    use tokio::time::timeout;

    use crate::server::{Options, TestServer, nothing};

    async fn empty() -> TestServer {
        TestServer::with(Options { empty: true, ..Default::default() }).await
    }

    fn input(token: &str) -> Value {
        json!({
            "token": token, "workspace_name": " Harbour  Bikes ",
            "workspace_address": " Harbour-Bikes ", "handle": "@Mia", "name": "Mia Larsen",
            "password": "harbour1234",
        })
    }

    #[tokio::test]
    async fn works() {
        let s = empty().await;
        // Only the latest link works.
        let (old, token) = (s.setup_token().await, s.setup_token().await);
        let e = s.nobody().fails("setup.complete", input(&old)).await;
        assert_eq!(
            (e.status, e.code.as_str(), e.message.as_str()),
            (404, "not_found", "This setup link doesn’t work.")
        );

        let browser = s.nobody().with("user-agent", &"é".repeat(301));
        let (done, _, mia) = browser.sign_in("setup.complete", input(&token)).await;
        let now = s.clock().now();
        assert_eq!(
            done,
            json!({
                "account": {"id": 1, "handle": "mia", "name": "Mia Larsen", "server_admin": true, "created_at": now},
                "workspace": {
                    "id": 1, "address": "harbour-bikes", "name": "Harbour Bikes", "role": "owner", "unread": false,
                    "mention_count": 0,
                },
            })
        );
        let user = json!({
            "id": 1, "kind": "human", "handle": "mia", "name": "Mia Larsen", "role": "owner", "status": "",
            "avatar_url": null, "created_at": now, "deactivated_at": null,
        });
        let me = json!({"user": user, "notify": "mentions"});
        let there = s.server.at("harbour-bikes");
        let ask = async |sql: &'static str| {
            let text = there.store.read(move |tx| Ok(tx.query_row(sql, [], |r| r.get::<_, String>(0))?)).await;
            serde_json::from_str::<Value>(&text.unwrap()).unwrap()
        };

        let boot = mia.call("client.boot", nothing()).await;
        let place = json!({
            "channel_id": 1, "last_read_id": 0, "notify": null, "unread_count": 0, "mention_count": 0,
            "unread_thread_ids": [], "counted_to": 0,
        });
        let mut general = json!({
            "id": 1, "kind": "public", "name": "general", "topic": "", "created_by": 1, "created_at": now,
            "archived_at": null, "member_count": 1, "member_ids": null, "last_message_id": null, "last_message_at": null,
        });
        let workspace = json!({
            "name": "Harbour Bikes", "general_id": 1, "created_at": boot["workspace"]["created_at"],
        });
        assert_eq!(
            (&boot["me"], &boot["workspace"], &boot["users"], &boot["seq"]),
            (&me, &workspace, &json!([user]), &json!(5))
        );

        let mut events = mia.events_since(0).await.until(|e| e["type"] == "ping").await;
        events.pop();
        let told: Vec<_> = events.iter().map(|e| (e["type"].as_str().unwrap(), &e["data"])).collect();
        let mut new = general.clone();
        new["member_count"] = json!(0);
        let expected = [
            ("workspace.updated", json!({"workspace": workspace})),
            ("user.created", json!({"user": user})),
            ("channel.created", json!({"channel": new})),
            ("member.joined", json!({"channel": general, "user_id": 1, "by_id": 1})),
            ("read.updated", json!({"membership": place})),
        ];
        assert_eq!(told, expected.iter().map(|(kind, data)| (*kind, data)).collect::<Vec<_>>());
        let to = "SELECT json_group_array(json_array(channel_id, user_id)) FROM events";
        assert_eq!(ask(to).await, json!([[null, null], [null, null], [null, null], [1, 1], [null, 1]]));
        general["me"] = place;
        assert_eq!(boot["channels"], json!([general]));

        // Nothing in clear text, and no link is left.
        let kept = "SELECT json_array(a.password_hash, length(s.hash), length(s.user_agent),
                                      (SELECT count(*) FROM links)) FROM accounts a, sessions s";
        let kept = s.ask_server(kept).await;
        assert!(kept[0].as_str().unwrap().starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{kept}");
        assert_eq!((&kept[1], &kept[2], &kept[3]), (&json!(32), &json!(300), &json!(0)));

        // Said before anything about the link, which is used up.
        for token in [&token, "nothing"] {
            let e = s.nobody().fails("setup.complete", input(token)).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", "moot is already set up."));
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = empty().await;
        s.setup_token().await;
        // With a wrong token: what gets as far as that is good input.
        let nobody = s.nobody();
        let with = |field: &str, value: Value| {
            let mut input = input("nothing");
            input[field] = value;
            input
        };
        let (long, longer) = ("é".repeat(80), "é".repeat(81));
        for (field, value) in [
            ("workspace_name", &long),
            ("name", &long),
            ("handle", &"a".repeat(32)),
            ("workspace_address", &"a".repeat(32)),
            ("password", &"é".repeat(10)),
            ("password", &" ".repeat(200)),
        ] {
            assert_eq!(nobody.fails("setup.complete", with(field, json!(value))).await.status, 404, "{field}: {value}");
        }
        for (field, value, message) in [
            ("workspace_name", "\u{200b} ", "Enter a name."),
            ("workspace_name", &longer, "Use at most 80 characters."),
            ("workspace_address", "", "Enter an address."),
            ("workspace_address", "harbour bikes", "Use small letters, numbers and dashes."),
            ("workspace_address", "api", "moot needs this address itself. Choose another."),
            ("name", "", "Enter a name."),
            ("name", &longer, "Use at most 80 characters."),
            ("handle", "@", "Enter a handle."),
            ("handle", "mia larsen", "Use letters, numbers, dots, dashes and underscores."),
            ("handle", "Channel", "That handle is taken."),
            ("password", &"é".repeat(9), "Use at least 10 characters."),
            ("password", &"é".repeat(201), "Use at most 200 characters."),
        ] {
            let e = nobody.fails("setup.complete", with(field, json!(value))).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (400, "invalid", message, Some(field)), "{value}");
        }
        for wrong in [with("name", json!(null)), with("role", json!("owner")), with("password", json!(1_234_567_890))] {
            assert_eq!(nobody.fails("setup.complete", wrong).await.code, "invalid");
        }
        let info = nobody.call("server.info", nothing()).await;
        assert_eq!(info["needs_setup"], true);
        assert!(!s.dir().join("workspaces").exists());
    }

    /// contract.md, section 10: who does not have the link cannot keep the server busy with hashing.
    #[tokio::test]
    async fn junk_costs_no_hash() {
        let s = empty().await;
        s.setup_token().await;
        let _turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap(); // nobody else gets one
        let answer = timeout(Duration::from_secs(2), s.nobody().fails("setup.complete", input("nothing"))).await;
        assert_eq!(answer.expect("it waits for a turn to hash").status, 404);
    }

    #[tokio::test]
    async fn two_at_once_make_one_account_and_one_workspace() {
        let s = empty().await;
        let token = s.setup_token().await;
        // Neither is hashed yet, so both have been let through the first look at the link.
        let turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap();
        let nobody = s.nobody();
        let call = |handle: &str| {
            let mut input = input(&token);
            input["handle"] = json!(handle);
            input["workspace_address"] = json!(handle);
            nobody.raw(nobody.request(axum::http::Method::POST, "/api/v1/setup.complete").json(&input))
        };
        let free = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            drop(turns);
        };
        let (one, two, ()) = join!(call("mia"), call("tom"), free);
        let mut got = [one.status().as_u16(), two.status().as_u16()];
        got.sort_unstable();
        assert_eq!(got, [200, 409]);
        let made = "SELECT json_array((SELECT count(*) FROM accounts), (SELECT count(*) FROM workspaces),
                                      (SELECT count(*) FROM memberships), count(*)) FROM sessions";
        assert_eq!(s.ask_server(made).await, json!([1, 1, 1, 1]));
        assert_eq!(std::fs::read_dir(s.dir().join("workspaces")).unwrap().count(), 1);
    }
}
