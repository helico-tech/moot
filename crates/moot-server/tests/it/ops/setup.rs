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
            "token": token, "workspace_name": " Harbour  Bikes ", "handle": "@Mia", "name": "Mia Larsen",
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
        let (me, _, mia) = browser.sign_in("setup.complete", input(&token)).await;
        let now = s.clock().now();
        let user = json!({
            "id": 1, "kind": "human", "handle": "mia", "name": "Mia Larsen", "role": "owner", "status": "",
            "avatar_url": null, "created_at": now, "deactivated_at": null,
        });
        assert_eq!(me, json!({"user": user, "notify": "mentions"}));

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
        assert_eq!(s.ask(to).await, json!([[null, null], [null, null], [null, null], [1, 1], [null, 1]]));
        general["me"] = place;
        assert_eq!(boot["channels"], json!([general]));

        // Nothing in clear text, and no link is left.
        let kept = s.ask(
            "SELECT json_array(u.password_hash, length(s.hash), length(s.user_agent), (SELECT count(*) FROM invites))
             FROM users u, sessions s",
        );
        let kept = kept.await;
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
            ("password", &"é".repeat(10)),
            ("password", &" ".repeat(200)),
        ] {
            assert_eq!(nobody.fails("setup.complete", with(field, json!(value))).await.status, 404, "{field}: {value}");
        }
        for (field, value, message) in [
            ("workspace_name", "\u{200b} ", "Enter a name."),
            ("workspace_name", &longer, "Use at most 80 characters."),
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
        assert_eq!((&info["needs_setup"], &info["name"]), (&json!(true), &json!(null)));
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
    async fn two_at_once_make_one_owner() {
        let s = empty().await;
        let token = s.setup_token().await;
        // Neither is hashed yet, so both have been let through the first look at the link.
        let turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap();
        let nobody = s.nobody();
        let call = |handle: &str| {
            let mut input = input(&token);
            input["handle"] = json!(handle);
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
        let made =
            "SELECT json_array((SELECT count(*) FROM users), (SELECT count(*) FROM channels), count(*)) FROM sessions";
        assert_eq!(s.ask(made).await, json!([1, 1, 1]));
    }
}
