use std::time::Duration;

const DAY: Duration = Duration::from_secs(86_400);

mod create {
    use serde_json::json;

    use super::DAY;
    use crate::server::{Options, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        let made = ada.call("invite.create", json!({"days": 1, "max_uses": 100})).await;
        let now = s.clock().now().0;
        let invite = json!({
            "id": 1, "created_by": ada.id, "created_at": now, "expires_at": now + 86_400_000, "max_uses": 100, "uses": 0,
        });
        assert_eq!(made["invite"], invite);
        let token = made["url"]
            .as_str()
            .unwrap()
            .strip_prefix(&format!("http://localhost:{}/test/invite#", s.addr.port()))
            .unwrap();
        assert_eq!(token.len(), 43, "{token}");
        let kept = s.ask("SELECT json_array(hex(hash)) FROM invites").await;
        let hash = moot_server::auth::hash(token).map(|b| format!("{b:02X}")).concat();
        assert_eq!(kept, json!([hash]));

        // A week and ten people when nobody says so. An owner may do it too, and each link is another one.
        let other = s.owner().call("invite.create", nothing()).await;
        let (invite, days) = (&other["invite"], (other["invite"]["expires_at"].as_i64().unwrap() - now) / 86_400_000);
        assert_eq!((days, &invite["max_uses"]), (7, &json!(10)));
        assert_ne!(other["url"], made["url"]);
        assert!(events.up_to_now().await.is_empty(), "nobody is told");
    }

    /// The address that people open, from what the browser says or from what the server was told.
    #[tokio::test]
    async fn the_address_in_the_link() {
        let s = TestServer::start().await;
        let olga = s.owner().with("host", "chat.example.com:8484");
        let start = |made: serde_json::Value| made["url"].as_str().unwrap().split_once('#').unwrap().0.to_string();
        let link = start(olga.call("invite.create", nothing()).await);
        assert_eq!(link, "http://chat.example.com:8484/test/invite");
        let cookie = format!("__Host-{}", olga.header("cookie"));
        let https = olga.with("x-forwarded-proto", "https").with("cookie", &cookie);
        assert_eq!(start(https.call("invite.create", nothing()).await), "https://chat.example.com:8484/test/invite");

        // It does not matter then how whoever makes it got here.
        let url = Some("https://chat.example.com".to_string());
        let s = TestServer::with(Options { url, ..Default::default() }).await;
        assert_eq!(start(s.owner().call("invite.create", nothing()).await), "https://chat.example.com/test/invite");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await.keeping();
        for client in [ada.with_token().await, s.owner().with_token().await, s.bot("bot").await] {
            // Said before anything about the input.
            for input in [nothing(), json!({"days": 0})] {
                let e = client.fails("invite.create", input).await;
                let browser = "Sign in with a browser to do this.";
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", browser));
            }
        }
        // 100 at most are open, whoever made them.
        for _ in 0..99 {
            ada.invite(json!({"days": 2})).await;
        }
        let olga = s.owner();
        olga.invite(json!({"days": 1})).await;
        for client in [&ada, &olga] {
            let e = client.fails("invite.create", nothing()).await;
            let most = "There are already 100 open invites. Revoke one first.";
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", most));
        }
        // One that has ended makes room, whichever way it did.
        ada.call("invite.revoke", json!({"invite_id": 7})).await;
        ada.invite(json!({"days": 2})).await;
        assert_eq!(ada.fails("invite.create", nothing()).await.status, 409);
        s.clock().advance(DAY);
        ada.invite(nothing()).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        for (field, value, message) in [
            ("days", 0, "Choose 1 to 30 days."),
            ("days", 31, "Choose 1 to 30 days."),
            ("max_uses", 0, "Choose 1 to 100 people."),
            ("max_uses", 101, "Choose 1 to 100 people."),
        ] {
            let e = olga.fails("invite.create", json!({field: value})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (400, "invalid", message, Some(field)));
        }
        for wrong in [json!({"days": -1}), json!({"days": 1.5}), json!({"max_uses": "10"}), json!({"uses": 0})] {
            assert_eq!(olga.fails("invite.create", wrong).await.code, "invalid");
        }
        assert_eq!(olga.call("invite.list", nothing()).await["count"], 0);
        olga.invite(json!({"days": 30, "max_uses": 100})).await;
    }
}

mod list {
    use serde_json::{Value, json};

    use super::DAY;
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, cara) = (s.member("ada").await, s.admin("ben").await, s.member("cara").await);
        let mut made = Vec::new();
        for (client, days) in [(&ada, 1), (&ben, 3), (&ada, 2), (&ada, 3)] {
            made.push(client.call("invite.create", json!({"days": days, "max_uses": 2})).await["invite"].take());
        }
        let page = |items: &[&Value]| json!({"items": items, "count": items.len(), "limit": 100, "truncated": false, "next_cursor": null});
        // Newest first, their own, and an admin all of them. The link is not in it.
        assert_eq!(ada.call("invite.list", nothing()).await, page(&[&made[3], &made[2], &made[0]]));
        assert_eq!(cara.call("invite.list", nothing()).await, page(&[]));
        for admin in [&ben, &s.owner()] {
            let all = page(&[&made[3], &made[2], &made[1], &made[0]]);
            assert_eq!(admin.call("invite.list", nothing()).await, all);
        }

        // Only those that still work: one was cancelled, one has expired, one was used up, and one was used.
        ada.call("invite.revoke", json!({"invite_id": made[2]["id"]})).await;
        s.clock().advance(DAY);
        let token = ben.invite(json!({"max_uses": 1})).await;
        let join = |token: &str, handle: &str| json!({"token": token, "handle": handle, "name": handle, "password": "ten or more"});
        s.nobody().sign_in("invite.accept", join(&token, "dan")).await;
        let twice = ben.call("invite.create", json!({"max_uses": 2})).await;
        let token = twice["url"].as_str().unwrap().split_once('#').unwrap().1;
        s.nobody().sign_in("invite.accept", join(token, "eve")).await;
        let mut twice = twice["invite"].clone();
        twice["uses"] = json!(1);
        assert_eq!(ben.call("invite.list", nothing()).await, page(&[&twice, &made[3], &made[1]]));
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        s.owner().invite(nothing()).await;
        // A bot has made none, and learns of none.
        assert_eq!(s.owner().call("invite.list", nothing()).await["count"], 1);
        assert_eq!(s.bot("bot").await.call("invite.list", nothing()).await["items"], json!([]));
        assert_eq!(s.gone("gus").await.fails("invite.list", nothing()).await.status, 404);
    }
}

mod revoke {
    use serde_json::json;

    use super::DAY;
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
        let mut events = ada.events().await;
        let (one, two) = (ada.invite(nothing()).await, ada.invite(nothing()).await);
        assert_eq!(ada.call("invite.revoke", json!({"invite_id": 1})).await, nothing());
        ben.call("invite.revoke", json!({"invite_id": 2})).await;
        for token in [one, two] {
            let e = s.nobody().fails("invite.show", json!({"token": token})).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (410, "gone", "This invite was cancelled."));
        }
        assert!(events.up_to_now().await.is_empty(), "nobody is told");

        // Again: nothing changes, not when it ended either. And one that expired stays expired.
        let when = "SELECT json_group_array(revoked_at) FROM invites";
        let before = s.ask(when).await;
        let old = ada.invite(json!({"days": 1})).await;
        s.clock().advance(DAY);
        for id in [1, 2, 3] {
            ada.call("invite.revoke", json!({"invite_id": id})).await;
        }
        assert_eq!(s.ask(when).await, json!([before[0], before[1], null]));
        assert_eq!(s.nobody().fails("invite.show", json!({"token": old})).await.message, "This invite has expired.");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let (ada, cara) = (s.member("ada").await, s.member("cara").await);
        let token = ada.invite(nothing()).await;
        // Another's, and one that never was.
        for (client, id) in [(&cara, 1), (&s.bot("bot").await, 1), (&ada, 99), (&s.owner(), 2)] {
            let e = client.fails("invite.revoke", json!({"invite_id": id})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str());
            assert_eq!(got, (404, "not_found", "That invite doesn’t exist."), "{id}");
        }
        s.nobody().call("invite.show", json!({"token": token})).await;
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM invites WHERE revoked_at IS NULL").await, json!([1]));
    }

    #[tokio::test]
    async fn bad_input() {
        let olga = TestServer::start().await;
        let olga = olga.owner();
        for wrong in [nothing(), json!({"invite_id": "1"}), json!({"invite_id": null})] {
            assert_eq!(olga.fails("invite.revoke", wrong).await.code, "invalid");
        }
    }
}

mod show {
    use std::time::Duration;

    use serde_json::json;

    use super::DAY;
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let made = ada.call("invite.create", json!({"days": 1})).await;
        let token = made["url"].as_str().unwrap().split_once('#').unwrap().1;
        let input = json!({"token": token});
        let shown = json!({
            "workspace_name": "Test", "invited_by": "ada", "expires_at": made["invite"]["expires_at"],
        });
        for client in [s.nobody(), s.bot("bot").await, ada] {
            assert_eq!(client.call("invite.show", input.clone()).await, shown);
        }
        // Looking uses nothing up.
        assert_eq!(s.owner().call("invite.list", nothing()).await["items"][0]["uses"], 0);
        // Until the last moment.
        s.clock().advance(DAY - Duration::from_millis(1));
        s.nobody().call("invite.show", input.clone()).await;
        s.clock().advance(Duration::from_millis(1));
        let e = s.nobody().fails("invite.show", input).await;
        assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (410, "gone", "This invite has expired."));
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let token = s.owner().invite(nothing()).await;
        // Neither a wrong one, nor part of the right one, nor a setup link.
        for wrong in ["", "nothing", &token[..42], &format!("{token} "), &s.setup_token().await] {
            let e = s.nobody().fails("invite.show", json!({"token": wrong})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str());
            assert_eq!(got, (404, "not_found", "This invite link doesn’t work."), "{wrong}");
        }
        for wrong in [nothing(), json!({"token": 1}), json!({"token": token, "handle": "ben"})] {
            assert_eq!(s.nobody().fails("invite.show", wrong).await.code, "invalid");
        }
    }
}

mod accept {
    use std::time::Duration;

    use serde_json::{Value, json};
    use tokio::join;
    use tokio::time::timeout;

    use super::DAY;
    use crate::server::{TestServer, nothing};

    fn input(token: &str, handle: &str) -> Value {
        json!({"token": token, "handle": handle, "name": "  Ben \t Okafor ", "password": "ten or more"})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let (mut hers, seq) = (olga.events().await, olga.call("client.boot", nothing()).await["seq"].as_i64().unwrap());
        let token = olga.invite(json!({"max_uses": 2})).await;

        let browser = s.nobody().with("user-agent", "Firefox");
        let (account, _, ben) = browser.sign_in("invite.accept", input(&token, " @Ben")).await;
        let now = s.clock().now();
        assert_eq!(
            account,
            json!({"id": 2, "handle": "ben", "name": "Ben Okafor", "server_admin": false, "created_at": now})
        );
        let user = json!({
            "id": 2, "kind": "human", "handle": "ben", "name": "Ben Okafor", "role": "member", "status": "",
            "avatar_url": null, "created_at": now, "deactivated_at": null,
        });
        let me = json!({"user": user, "notify": "mentions"});
        let boot = ben.call("client.boot", nothing()).await;
        let place = json!({
            "channel_id": s.general, "last_read_id": 0, "notify": null, "unread_count": 0, "mention_count": 0,
            "unread_thread_ids": [], "counted_to": 0,
        });
        assert_eq!((&boot["me"], &boot["channels"][0]["me"]), (&me, &place));
        assert_eq!(boot["channels"].as_array().unwrap().len(), 1, "in `general` only");

        // Everyone hears of the new person, and only they of their own place.
        let mut channel = boot["channels"][0].clone();
        channel.as_object_mut().unwrap().remove("me");
        assert_eq!(channel["member_count"], 2);
        let told = |events: &[Value]| -> Vec<(String, Value)> {
            events.iter().map(|e| (e["type"].as_str().unwrap().into(), e["data"].clone())).collect()
        };
        let created = ("user.created".to_string(), json!({"user": user}));
        let joined = ("member.joined".to_string(), json!({"channel": channel, "user_id": 2, "by_id": 2}));
        let read = ("read.updated".to_string(), json!({"membership": place}));
        let mut events = ben.events_since(seq).await.until(|e| e["type"] == "ping").await;
        events.pop();
        assert_eq!(told(&events), [created.clone(), joined.clone(), read]);
        assert_eq!(told(&hers.up_to_now().await), [created, joined]);

        // The password is the one that was typed, and kept as a hash.
        s.nobody().sign_in("auth.login", json!({"handle": "ben", "password": "ten or more"})).await;
        let kept = s.ask_server("SELECT json_array(password_hash) FROM accounts WHERE id = 2").await;
        assert!(kept[0].as_str().unwrap().starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{kept}");

        // Who is signed in gets a second account, and this browser switches to it.
        let (_, _, eve) = ben.sign_in("invite.accept", input(&token, "eve")).await;
        assert_eq!(eve.call("client.boot", nothing()).await["me"]["user"]["handle"], "eve");
        // And the server knows where they are.
        let there = "SELECT json_group_array(json_array(account_id, workspace_id)) FROM memberships";
        assert_eq!(s.ask_server(there).await, json!([[1, 1], [2, 1], [3, 1]]));
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let nobody = s.nobody();
        let (long, longer) = ("é".repeat(80), "é".repeat(81));
        // With a wrong token: what gets as far as that is good input.
        let with = |field: &str, value: Value| {
            let mut input = input("nothing", "ben");
            input[field] = value;
            input
        };
        for (field, value) in [("name", &long), ("handle", &"a".repeat(32)), ("password", &"é".repeat(10))] {
            let e = nobody.fails("invite.accept", with(field, json!(value))).await;
            assert_eq!((e.status, e.message.as_str()), (404, "This invite link doesn’t work."), "{field}: {value}");
        }
        for (field, value, message) in [
            ("name", " ", "Enter a name."),
            ("name", &longer, "Use at most 80 characters."),
            ("handle", "", "Enter a handle."),
            ("handle", "ben okafor", "Use letters, numbers, dots, dashes and underscores."),
            ("handle", "everyone", "That handle is taken."),
            ("password", "too short", "Use at least 10 characters."),
            ("password", &"é".repeat(201), "Use at most 200 characters."),
        ] {
            let e = nobody.fails("invite.accept", with(field, json!(value))).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (400, "invalid", message, Some(field)), "{value}");
        }
        for wrong in [nothing(), with("token", json!(1)), with("role", json!("owner"))] {
            assert_eq!(nobody.fails("invite.accept", wrong).await.code, "invalid");
        }
        assert_eq!(s.ask_server("SELECT json_array(count(*)) FROM accounts").await, json!([1]));
    }

    /// testing.md, section 9.5: one that has ended lets nobody in, and says how it ended.
    #[tokio::test]
    async fn one_that_has_ended() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let used = olga.invite(json!({"days": 1, "max_uses": 1})).await;
        let old = olga.invite(json!({"days": 1})).await;
        let cancelled = olga.invite(json!({"days": 1})).await;
        olga.call("invite.revoke", json!({"invite_id": 3})).await;
        s.nobody().sign_in("invite.accept", input(&used, "ben")).await;
        // They say the same when all of them would have expired.
        s.clock().advance(DAY);
        for (token, how) in [(used, "was already used"), (old, "has expired"), (cancelled, "was cancelled")] {
            for (op, input) in [("invite.accept", input(&token, "cara")), ("invite.show", json!({"token": token}))] {
                let e = s.nobody().fails(op, input).await;
                let got = (e.status, e.code.as_str(), e.message, e.field);
                assert_eq!(got, (410, "gone", format!("This invite {how}."), None));
            }
        }
        // Said before anything about the handle.
        assert_eq!(s.nobody().fails("invite.accept", input("nothing", "ben")).await.status, 404);
        assert_eq!(s.ask("SELECT json_array(count(*)) FROM users").await, json!([2]));
    }

    #[tokio::test]
    async fn a_taken_handle_costs_no_use() {
        let s = TestServer::start().await;
        s.gone("gus").await;
        s.workspace("other").await.member("cara").await;
        let mut hers = s.owner().events().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        // Somebody's who is here, who has gone, and who is in another workspace: a handle is for the whole server.
        for handle in ["olga", "@OLGA", "gus", "cara"] {
            let e = s.nobody().fails("invite.accept", input(&token, handle)).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (409, "conflict", "That handle is taken. If it is yours, sign in.", Some("handle")));
        }
        assert!(hers.up_to_now().await.is_empty());
        s.nobody().sign_in("invite.accept", input(&token, "ben")).await;
    }

    /// contract.md, section 10: who has no link that works cannot keep the server busy with hashing.
    #[tokio::test]
    async fn junk_costs_no_hash() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let (token, cancelled) = (olga.invite(nothing()).await, olga.invite(nothing()).await);
        olga.call("invite.revoke", json!({"invite_id": 2})).await;
        let _turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap(); // nobody else gets one
        for (token, handle, status) in [("nothing", "ben", 404), (&cancelled, "ben", 410), (&token, "olga", 409)] {
            let answer = timeout(Duration::from_secs(2), s.nobody().fails("invite.accept", input(token, handle))).await;
            assert_eq!(answer.expect("it waits for a turn to hash").status, status);
        }
    }

    /// Two who send the form at the same moment, with a password that takes a while to hash.
    async fn at_once(s: &TestServer, token: &str, handles: [&str; 2]) -> Vec<(u16, Value)> {
        // Neither is hashed yet, so both have been let through the first look at the link.
        let turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap();
        let nobody = s.nobody();
        let call = async |handle: &str| {
            let request = nobody.request(axum::http::Method::POST, "/test/api/v1/invite.accept");
            let res = nobody.raw(request.json(&input(token, handle))).await;
            (res.status().as_u16(), res.json::<Value>().await.unwrap())
        };
        let free = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            drop(turns);
        };
        let (one, two, ()) = join!(call(handles[0]), call(handles[1]), free);
        let mut got = vec![one, two];
        got.sort_unstable_by_key(|(status, _)| *status);
        got
    }

    #[tokio::test]
    async fn of_two_at_once_one_gets_the_last_use() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        let got = at_once(&s, &token, ["ben", "cara"]).await;
        assert_eq!((got[0].0, got[1].0), (200, 410));
        assert_eq!(got[1].1["error"]["message"], "This invite was already used.");
        assert_eq!(s.ask("SELECT json_array((SELECT count(*) FROM users), uses) FROM invites").await, json!([2, 1]));
        // Nor is the other one left with an account that is in no workspace.
        let made = "SELECT json_array((SELECT count(*) FROM accounts), (SELECT count(*) FROM sessions))";
        assert_eq!(s.ask_server(made).await, json!([2, 2]));
    }

    #[tokio::test]
    async fn of_two_at_once_one_gets_the_handle() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 2})).await;
        let got = at_once(&s, &token, ["ben", "Ben"]).await;
        assert_eq!((got[0].0, got[1].0, &got[1].1["error"]["field"]), (200, 409, &json!("handle")));
        s.nobody().sign_in("invite.accept", input(&token, "cara")).await;
    }
}

mod start {
    use serde_json::{Value, json};

    use super::DAY;
    use crate::server::{TestServer, nothing};

    fn input(token: &str, handle: &str) -> Value {
        json!({"token": token, "handle": handle, "name": "  Ben \t Okafor "})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        let start = s.nobody().call("invite.start", input(&token, " @Ben")).await;
        let user = &start["options"]["publicKey"]["user"];
        assert_eq!((&user["name"], &user["displayName"]), (&json!("ben"), &json!("Ben Okafor")));
        // Nobody is here yet, and nothing is used up.
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 1);
        assert_eq!(s.ask("SELECT json(uses) FROM invites").await, 0);
        s.nobody().call("invite.start", input(&token, "ben")).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        s.workspace("other").await.member("cara").await;
        let (token, old) = (s.owner().invite(nothing()).await, s.owner().invite(json!({"days": 1})).await);
        for (field, value, message) in [
            ("name", "", "Enter a name."),
            ("name", &"é".repeat(81), "Use at most 80 characters."),
            ("handle", "ben okafor", "Use letters, numbers, dots, dashes and underscores."),
        ] {
            let mut input = input(&token, "ben");
            input[field] = json!(value);
            let e = s.nobody().fails("invite.start", input).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some(field)));
        }
        // Of anybody on the server.
        for handle in ["olga", "@Cara"] {
            let e = s.nobody().fails("invite.start", input(&token, handle)).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (409, "conflict", Some("handle")));
            assert!(e.message.starts_with("That handle is taken."), "{}", e.message);
        }
        for wrong in [nothing(), json!({"token": token, "handle": "ben", "name": "Ben", "password": "ten or more"})] {
            assert_eq!(s.nobody().fails("invite.start", wrong).await.code, "invalid");
        }
        s.clock().advance(DAY);
        let e = s.nobody().fails("invite.start", input(&old, "ben")).await;
        assert_eq!((e.status, e.message.as_str()), (410, "This invite has expired."));
        assert_eq!(s.nobody().fails("invite.start", input("nothing", "ben")).await.status, 404);
    }
}

mod finish {
    use axum::http::Method;
    use serde_json::{Value, json};
    use tokio::join;

    use crate::ops::types;
    use crate::passkey::Passkey;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::{origin, sign_in};

    /// The start, and what the browser answers to it.
    async fn ready(s: &TestServer, token: &str, handle: &str) -> (Passkey, Value) {
        let start = json!({"token": token, "handle": handle, "name": "Ben Okafor"});
        let start = s.nobody().call("invite.start", start).await;
        let (key, credential) = Passkey::make(&start, &origin(&s.nobody()));
        (key, json!({"attempt": start["attempt"], "credential": credential}))
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let bot = s.bot("ben").await;
        let mut hers = s.owner().events().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        let (key, input) = ready(&s, &token, "ben").await;
        let (account, _, ben) = s.nobody().sign_in("invite.finish", input).await;
        let now = s.clock().now();
        let expected =
            json!({"id": 2, "handle": "ben", "name": "Ben Okafor", "server_admin": false, "created_at": now});
        assert_eq!(account, expected);
        let boot = ben.call("client.boot", nothing()).await;
        assert_eq!((&boot["me"]["user"]["handle"], &boot["me"]["user"]["role"]), (&json!("ben"), &json!("member")));
        assert_eq!(boot["channels"].as_array().unwrap().len(), 1, "in `general` only");
        // The bot gave way, and heard nothing more than the others.
        let told = hers.up_to_now().await;
        assert_eq!(types(&told), ["user.updated", "user.created", "member.joined"]);
        assert_eq!(told[0]["data"]["user"]["id"], bot.id);
        let own = ben.events_since(0).await.until(|e| e["type"] == "ping").await;
        assert!(types(&own).contains(&"read.updated"));
        assert_eq!(s.ask_server("SELECT json_array(password_hash) FROM accounts WHERE id = 2").await, json!([null]));
        assert_eq!(sign_in(&s.nobody(), &key).await.id, ben.id);
        assert_eq!(ben.call("account.show", nothing()).await["workspaces"]["count"], 1);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (token, other) = (s.owner().invite(nothing()).await, s.owner().invite(nothing()).await);
        // What changed since the start counts: the handle is taken, and the invite cancelled.
        let ((_, taken), (_, cancelled)) = (ready(&s, &token, "ben").await, ready(&s, &other, "cara").await);
        s.member("ben").await;
        s.owner().call("invite.revoke", json!({"invite_id": 2})).await;
        let e = s.nobody().fails("invite.finish", taken).await;
        assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (409, "conflict", Some("handle")));
        let e = s.nobody().fails("invite.finish", cancelled).await;
        assert_eq!((e.status, e.message.as_str()), (410, "This invite was cancelled."));
        for wrong in [nothing(), json!({"attempt": 1, "credential": {}}), json!({"attempt": "x", "credential": 1})] {
            assert_eq!(s.nobody().fails("invite.finish", wrong).await.code, "invalid");
        }
        let made = "SELECT json_array((SELECT count(*) FROM accounts), (SELECT count(*) FROM passkeys))";
        assert_eq!(s.ask_server(made).await, json!([2, 0]));
    }

    #[tokio::test]
    async fn of_two_at_once_one_gets_the_last_use() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        let ((_, ben), (_, cara)) = (ready(&s, &token, "ben").await, ready(&s, &token, "cara").await);
        let call = async |input: Value| {
            let nobody = s.nobody();
            nobody.raw(nobody.request(Method::POST, "/test/api/v1/invite.finish").json(&input)).await.status().as_u16()
        };
        let (one, two) = join!(call(ben), call(cara));
        assert_eq!((one.min(two), one.max(two)), (200, 410));
        assert_eq!(s.ask("SELECT json_array((SELECT count(*) FROM users), uses) FROM invites").await, json!([2, 1]));
        let made = "SELECT json_array((SELECT count(*) FROM accounts), (SELECT count(*) FROM passkeys))";
        assert_eq!(s.ask_server(made).await, json!([2, 1]));
    }
}
