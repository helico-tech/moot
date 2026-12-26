mod start {
    use serde_json::json;

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (one, two) =
            (s.nobody().call("auth.start", nothing()).await, s.owner().call("auth.start", nothing()).await);
        assert_eq!(one["attempt"].as_str().unwrap().len(), 43);
        assert_ne!(one["attempt"], two["attempt"]);
        // Any passkey for this host name, so no list of them, and no field that waits for one.
        let challenge = one["options"]["publicKey"]["challenge"].clone();
        assert_ne!(challenge, two["options"]["publicKey"]["challenge"]);
        let options = json!({"publicKey": {
            "challenge": challenge, "timeout": 300_000, "rpId": "localhost", "allowCredentials": [],
            "userVerification": "required",
        }});
        assert_eq!(one["options"], options);
    }
}

mod finish {
    use std::time::Duration;

    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{TestServer, nothing};
    use crate::signing_in::{TOO_LATE, another, show, sign_in};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (key, made, ada) = another(&ada, "Mine").await;
        s.clock().advance(Duration::from_secs(60));
        let now = s.clock().now().0;
        let browser = s.nobody().with("user-agent", "Firefox");
        let (account, cookie, again) = browser.sign_in("auth.finish", show(&browser, &key).await).await;
        assert_eq!(account, ada.call("account.show", nothing()).await["account"]);
        assert!(cookie.ends_with("; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000"), "{cookie}");
        assert_eq!(again.call("client.boot", nothing()).await["me"]["user"]["id"], ada.id);
        let kept = "SELECT json_array(passkey_id, verified_at, user_agent, created_at) FROM sessions ORDER BY id DESC";
        assert_eq!(s.ask_server(kept).await, json!([made["id"], now, "Firefox", now]));
        let used = again.call("passkey.list", nothing()).await["items"][0].clone();
        assert_eq!((&used["last_used_at"], &used["created_at"]), (&json!(now), &json!(now - 60_000)));
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");

        // Most have a counter that stays 0. One that counts must go on counting: else there are two of it.
        let counted = async |counter: u32| {
            let start = s.nobody().call("auth.start", nothing()).await;
            let credential =
                key.show_with(&start, &crate::signing_in::origin(&s.nobody()), |says| says.counter = counter);
            json!({"attempt": start["attempt"], "credential": credential})
        };
        s.nobody().sign_in("auth.finish", counted(7).await).await;
        assert_eq!(s.nobody().fails("auth.finish", counted(7).await).await.status, 400);
        s.nobody().sign_in("auth.finish", counted(8).await).await;
    }

    #[tokio::test]
    async fn the_fifty_first_session_ends_the_one_used_longest_ago() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (key, _, ada) = another(&ada, "Mine").await;
        for _ in 0..49 {
            s.clock().advance(Duration::from_secs(1));
            sign_in(&s.nobody(), &key).await;
        }
        ada.call("client.boot", nothing()).await;
        // In a session of hers it stays that one.
        s.clock().advance(Duration::from_secs(1));
        let ada = sign_in(&ada, &key).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 50);
        s.clock().advance(Duration::from_secs(1));
        let new = sign_in(&s.nobody(), &key).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 50);
        for client in [&ada, &new] {
            client.call("client.boot", nothing()).await;
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (key, _, _) = another(&s.member("ada").await, "Mine").await;
        let good = show(&s.nobody(), &key).await;
        for wrong in [
            nothing(),
            json!({"attempt": good["attempt"]}),
            json!({"attempt": good["attempt"], "credential": "text"}),
            json!({"attempt": good["attempt"], "credential": []}),
            json!({"attempt": good["attempt"], "credential": good["credential"], "handle": "ada"}),
        ] {
            assert_eq!(s.nobody().fails("auth.finish", wrong).await.code, "invalid");
        }
        let mut long = good.clone();
        long["credential"]["more"] = json!("x".repeat(16 * 1024));
        let e = s.nobody().fails("auth.finish", long).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("credential")));
        // None of these was looked at, so the attempt is still there. What is an object and no passkey uses it up.
        s.nobody().sign_in("auth.finish", good).await;
        let mut empty = show(&s.nobody(), &key).await;
        empty["credential"] = json!({"id": "a secret of the browser"});
        let e = s.nobody().fails("auth.finish", empty.clone()).await;
        assert_eq!((e.status, e.message.as_str()), (400, crate::signing_in::DID_NOT_WORK));
        assert_eq!(s.nobody().fails("auth.finish", empty).await.message, TOO_LATE);
        assert_eq!(s.nobody().fails("auth.finish", json!({"attempt": "", "credential": {}})).await.message, TOO_LATE);
    }
}

mod use_link {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let link = s.sign_in_token(&ada).await;
        let browser = s.nobody().with("user-agent", "Firefox");
        let (account, _, new) = browser.sign_in("auth.use_link", json!({"token": link})).await;
        assert_eq!(account, ada.call("account.show", nothing()).await["account"]);
        assert_eq!(new.call("client.boot", nothing()).await["me"]["user"]["id"], ada.id);
        let kept = "SELECT json_array(passkey_id, verified_at, user_agent) FROM sessions ORDER BY id DESC";
        assert_eq!(s.ask_server(kept).await, json!([null, s.clock().now(), "Firefox"]));
        // It ends nothing else.
        ada.call("client.boot", nothing()).await;
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let link = s.sign_in_token(&s.owner()).await;
        for wrong in ["", "nothing", &link[..42], &format!("{link} ")] {
            let e = s.nobody().fails("auth.use_link", json!({"token": wrong})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str());
            assert_eq!(got, (404, "not_found", "This link doesn’t work."));
        }
        for wrong in [nothing(), json!({"token": 1}), json!({"token": link, "handle": "olga"})] {
            assert_eq!(s.nobody().fails("auth.use_link", wrong).await.code, "invalid");
        }
        s.nobody().sign_in("auth.use_link", json!({"token": link})).await;
    }
}

mod demo {
    use std::time::Duration;

    use serde_json::json;

    use crate::server::{Options, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
        let nobody = s.nobody().at("harbour-bikes");
        // Whoever can be picked is somebody, and in a workspace. Noor has left.
        let people = nobody.call("server.info", nothing()).await["demo"].clone();
        assert_eq!(people[0], json!({"handle": "mia", "name": "Mia Larsen"}));
        assert_eq!(people.as_array().unwrap().len(), 10);
        for person in people.as_array().unwrap() {
            let (account, _, client) = nobody.sign_in("auth.demo", json!({"handle": person["handle"]})).await;
            assert_eq!(account["name"], person["name"]);
            assert_eq!(client.call("client.boot", nothing()).await["me"]["user"]["handle"], person["handle"]);
        }
        // Nobody there has a passkey, so every session is fresh.
        let (_, _, mia) = nobody.sign_in("auth.demo", json!({"handle": "@Mia"})).await;
        s.clock().advance(Duration::from_secs(3600));
        mia.call("account.sign_in_link", json!({"account_id": 2})).await;
        let (_, _, mia) = crate::signing_in::another(&mia, "One").await;
        s.clock().advance(Duration::from_secs(3600));
        mia.call("passkey.start", nothing()).await;
        // Nor do they work at another address there.
        assert_eq!(nobody.with("host", "127.0.0.1").fails("auth.demo", json!({"handle": "mia"})).await.status, 400);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
        let e = s.nobody().fails("auth.demo", json!({"handle": "nemo"})).await;
        assert_eq!(
            (e.status, e.code.as_str(), e.message.as_str()),
            (404, "not_found", "There is nobody called @nemo.")
        );
        // The bot has no account.
        assert_eq!(s.nobody().fails("auth.demo", json!({"handle": "workshop-bot"})).await.status, 404);
        let e = s.nobody().fails("auth.demo", json!({"handle": "no handle"})).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("handle")));
        for wrong in [nothing(), json!({"handle": 1}), json!({"handle": "mia", "password": "x"})] {
            assert_eq!(s.nobody().fails("auth.demo", wrong).await.code, "invalid");
        }
    }
}

mod login {
    use std::time::Duration;

    use axum::http::Method;
    use moot_server::auth;
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};
    use tokio::time::sleep;

    use crate::server::{Client, Options, TestServer, nothing};

    const PASSWORD: &str = "ten or more";
    const WRONG: &str = "That handle and password don’t match.";

    fn input(handle: &str, password: &str) -> Value {
        json!({"handle": handle, "password": password})
    }

    async fn ada(s: &TestServer) -> Client {
        let ada = s.member("ada").await;
        s.set_password(&ada, PASSWORD).await;
        ada
    }

    async fn sessions(s: &TestServer) -> Value {
        s.ask_server("SELECT json_group_array(account_id) FROM (SELECT account_id FROM sessions ORDER BY id)").await
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = ada(&s).await;
        let (account, _, again) = s.nobody().sign_in("auth.login", input(" @Ada", PASSWORD)).await;
        let now = s.clock().now();
        let hers = json!({"id": ada.account, "handle": "ada", "name": "ada", "server_admin": false, "created_at": now});
        assert_eq!(account, hers);
        assert_eq!(again.call("client.boot", nothing()).await["me"]["user"]["id"], ada.id);
        // The one cookie is for all workspaces.
        let other = s.workspace("other").await;
        other.member("ada").await;
        again.at("other").call("client.boot", nothing()).await;

        // With a session: a new one is made, and the old one stays.
        let (_, _, third) = again.sign_in("auth.login", input("ada", PASSWORD)).await;
        assert_ne!(third.header("cookie"), again.header("cookie"));
        for client in [&ada, &again, &third] {
            client.call("client.boot", nothing()).await;
        }
        assert_eq!(sessions(&s).await, json!([1, ada.account, ada.account, 3, ada.account, ada.account]));
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let nobody = s.nobody();
        ada(&s).await;
        s.bot("bot").await;
        let gone = s.gone("gus").await;
        s.set_password(&gone, PASSWORD).await;
        let before = sessions(&s).await;
        for (handle, password) in [
            ("ada", "ten or morE"),
            ("ada", " ten or more"),
            ("ada", ""),
            ("ada", &"x".repeat(200)),
            ("ben", PASSWORD),
            ("no handle", PASSWORD),
            ("", ""),
            ("bot", PASSWORD),
            ("gus", "ten or morE"),
        ] {
            let e = nobody.fails("auth.login", input(handle, password)).await;
            assert_eq!(
                (e.status, e.code.as_str(), e.message.as_str(), e.field),
                (401, "unauthorized", WRONG, None),
                "{handle}"
            );
        }
        let e = nobody.fails("auth.login", input("ada", &"x".repeat(201))).await;
        assert_eq!(
            (e.status, e.message.as_str(), e.field.as_deref()),
            (400, "Use at most 200 characters.", Some("password"))
        );
        for wrong in [json!({"handle": "ada"}), json!({"handle": "ada", "password": PASSWORD, "remember": true})] {
            assert_eq!(nobody.fails("auth.login", wrong).await.code, "invalid");
        }
        assert_eq!(sessions(&s).await, before);

        // Who is deactivated in a workspace still has an account, and that is all.
        let (_, _, gus) = nobody.sign_in("auth.login", input("gus", PASSWORD)).await;
        assert_eq!(gus.fails("client.boot", nothing()).await.status, 404);
        assert_eq!(gus.call("account.show", nothing()).await["workspaces"]["items"], json!([]));
    }

    #[tokio::test]
    async fn the_cookie_fits_the_address() {
        let s = TestServer::with(Options { url: Some("https://chat.example.com".into()), ..Default::default() }).await;
        ada(&s).await;
        let end = "; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000";
        let nobody = s.nobody();
        for (client, name, end) in [
            (nobody.clone(), "moot_session", end.to_string()),
            (nobody.clone().with("x-forwarded-proto", "https"), "__Host-moot_session", format!("{end}; Secure")),
            (nobody.with("host", "chat.example.com"), "__Host-moot_session", format!("{end}; Secure")),
        ] {
            let (_, cookie, ada) = client.sign_in("auth.login", input("ada", PASSWORD)).await;
            let secret = cookie.strip_prefix(&format!("{name}=")).and_then(|c| c.strip_suffix(&end));
            let secret = secret.unwrap_or_else(|| panic!("{cookie}"));
            assert_eq!(secret.len(), 43);
            ada.call("client.boot", nothing()).await;
        }
    }

    /// Whoever measures the answer does not learn which handles exist: a wrong password and an unknown handle both wait for
    /// a turn to hash. That the two hashes take the same time is tested beside them, in `auth.rs`.
    #[tokio::test]
    async fn an_unknown_handle_costs_a_hash_too() {
        let s = TestServer::start().await;
        ada(&s).await;
        let turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap();
        let ask = |handle: &'static str| {
            let nobody = s.nobody();
            tokio::spawn(async move { nobody.fails("auth.login", input(handle, "ten or morE")).await.message })
        };
        let asked = ["ada", "ben", "no handle"].map(ask);
        sleep(Duration::from_millis(300)).await;
        assert!(asked.iter().all(|one| !one.is_finished()), "one was answered without a hash");
        drop(turns);
        for one in asked {
            assert_eq!(one.await.unwrap(), WRONG);
        }
    }

    #[tokio::test]
    async fn what_changes_while_the_password_is_checked_counts() {
        let s = TestServer::start().await;
        let ada = ada(&s).await;
        // The same password, kept anew: it fits, so a sign-in that reads the hash after the change is let in. The one here must
        // have read it before. Too early is seen, and then it waits longer.
        for wait in [100, 1000, 5000] {
            let before = sessions(&s).await;
            let new = auth::hash_password(&s.app, PASSWORD.into()).await.unwrap();
            let turns = s.app.hashers.clone().acquire_many_owned(4).await.unwrap();
            let nobody = s.nobody();
            let ask = tokio::spawn(async move {
                let request = nobody.request(Method::POST, "/api/v1/auth.login");
                let res = nobody.raw(request.json(&input("ada", PASSWORD))).await;
                (res.status().as_u16(), res.json::<Value>().await.unwrap()["error"]["message"].clone())
            });
            sleep(Duration::from_millis(wait)).await;
            let (sql, id) = ("UPDATE accounts SET password_hash = ?1 WHERE id = ?2", ada.account);
            s.server.accounts.write(move |tx, _| Ok(tx.execute(sql, (new, id))?)).await.unwrap();
            drop(turns);
            let got = ask.await.unwrap();
            if got.0 != 200 {
                assert_eq!(got, (401, json!(WRONG)));
                assert_eq!(sessions(&s).await, before);
                return;
            }
        }
        panic!("it never read the hash");
    }

    #[tokio::test]
    async fn the_fifty_first_session_ends_the_one_used_longest_ago() {
        let s = TestServer::start().await;
        let ada = ada(&s).await;
        let ben = s.member("ben").await;
        let second = Duration::from_secs(1);
        s.clock().advance(second);
        let (_, _, old) = s.nobody().sign_in("auth.login", input("ada", PASSWORD)).await;
        // Her first one is used again, more than an hour later. So the second one is the one to go.
        s.clock().advance(Duration::from_secs(3600));
        ada.call("client.boot", nothing()).await;
        for _ in 0..48 {
            s.clock().advance(second);
            s.nobody().sign_in("auth.login", input("ada", PASSWORD)).await;
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 50);
        s.clock().advance(second);
        let (_, _, new) = s.nobody().sign_in("auth.login", input("ada", PASSWORD)).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 50);
        for client in [&ada, &new, &ben] {
            client.call("client.boot", nothing()).await;
        }
        assert_eq!(old.fails("client.boot", nothing()).await.status, 401);
    }
}

mod logout {
    use axum::http::Method;
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{Client, TestServer, nothing};

    /// Signs out: the `Set-Cookie` of the answer.
    async fn sign_out(client: &Client) -> String {
        let res = client.raw(client.request(Method::POST, "/api/v1/auth.logout").json(&nothing())).await;
        assert_eq!(res.status(), 200);
        let cookie = res.headers()["set-cookie"].to_str().unwrap().to_string();
        assert_eq!(res.json::<serde_json::Value>().await.unwrap(), json!({}));
        cookie
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (other, token) = (ada.with_session().await, ada.with_token().await);
        // So that this call would also note that the session is used, and send the cookie again.
        s.clock().advance(std::time::Duration::from_secs(3600));
        assert_eq!(sign_out(&ada).await, "moot_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");

        // The cookie is worth nothing, also to who kept it.
        for op in ["client.boot", "auth.logout"] {
            let e = ada.fails(op, nothing()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
        }
        other.call("client.boot", nothing()).await;
        token.call("client.boot", nothing()).await;
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");

        let secure = other.header("cookie").replace("moot_session", "__Host-moot_session");
        let other = other.with("cookie", &secure).with("x-forwarded-proto", "https");
        assert_eq!(sign_out(&other).await, "__Host-moot_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (client, status, message) in [
            (s.nobody(), 401, "Sign in to go on."),
            // A token belongs to a user of one workspace.
            (ada.with_token().await, 401, "Sign in to go on."),
            (s.bot("bot").await, 401, "Sign in to go on."),
        ] {
            let e = client.fails("auth.logout", nothing()).await;
            assert_eq!((e.status, e.message.as_str()), (status, message));
        }
        ada.call("client.boot", nothing()).await;
    }
}
