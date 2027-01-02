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
        let mut all = Vec::new();
        for _ in 0..49 {
            s.clock().advance(Duration::from_secs(1));
            all.push(sign_in(&s.nobody(), &key).await);
        }
        ada.call("client.boot", nothing()).await;
        // In a session of hers it stays that one.
        s.clock().advance(Duration::from_secs(1));
        let ada = sign_in(&ada, &key).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 50);
        s.clock().advance(Duration::from_secs(1));
        let new = sign_in(&s.nobody(), &key).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM sessions WHERE account_id = 2").await, 50);
        for client in [&ada, &new, &all[1]] {
            client.call("client.boot", nothing()).await;
        }
        assert_eq!(all[0].fails("client.boot", nothing()).await.status, 401);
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
    use std::time::Duration;

    use axum::http::Method;
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{Options, TestServer, nothing};
    use crate::signing_in::with_link;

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
    async fn the_cookie_fits_the_address() {
        let s = TestServer::with(Options { url: Some("https://chat.example.com".into()), ..Default::default() }).await;
        let end = "; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000";
        let nobody = s.nobody();
        for (client, name, end) in [
            (nobody.clone(), &*format!("moot_session_{}", s.addr.port()), end.to_string()),
            (nobody.clone().with("x-forwarded-proto", "https"), "__Host-moot_session", format!("{end}; Secure")),
            (nobody.with("host", "chat.example.com"), "__Host-moot_session", format!("{end}; Secure")),
        ] {
            let link = json!({"token": s.sign_in_token(&s.owner()).await});
            let (_, cookie, olga) = client.sign_in("auth.use_link", link).await;
            let secret = cookie.strip_prefix(&format!("{name}=")).and_then(|c| c.strip_suffix(&end));
            let secret = secret.unwrap_or_else(|| panic!("{cookie}"));
            assert_eq!(secret.len(), 43);
            olga.call("client.boot", nothing()).await;
        }
    }

    #[tokio::test]
    async fn over_the_session_of_somebody_else() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        // So that this call also notes that Ben's session is used, which sends his cookie again.
        s.clock().advance(Duration::from_secs(3601));
        let request = ben.request(Method::POST, "/api/v1/auth.use_link");
        let res = ben.raw(request.json(&json!({"token": s.sign_in_token(&ada).await}))).await;
        let cookies: Vec<_> = res.headers().get_all("set-cookie").iter().collect();
        assert_eq!(cookies.len(), 1);
        let hers = ben.clone().with("cookie", cookies[0].to_str().unwrap().split(';').next().unwrap());
        assert_eq!(hers.call("account.show", nothing()).await["account"]["handle"], "ada");
        // His stays as it is.
        assert_eq!(ben.call("account.show", nothing()).await["account"]["handle"], "ben");
    }

    /// Who is deactivated in a workspace still has an account, and that is all.
    #[tokio::test]
    async fn somebody_who_is_in_no_workspace() {
        let s = TestServer::start().await;
        let gus = with_link(&s, &s.nobody(), &s.gone("gus").await).await;
        assert_eq!(gus.fails("client.boot", nothing()).await.status, 404);
        assert_eq!(gus.call("account.show", nothing()).await["workspaces"], json!([]));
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

mod use_provider {
    use serde_json::json;

    use crate::provider::{new_person, server, through};
    use crate::server::nothing;

    #[tokio::test]
    async fn works() {
        let (s, small) = server().await;
        new_person(&s, &small, "cara", "7").await;
        let (to, cara) = through(&small, &s.nobody(), "auth.use_provider", json!({"to": "/test/c/1"}), "7").await;
        assert_eq!(to, "/test/c/1");
        let shown = cara.call("account.show", nothing()).await;
        assert_eq!((&shown["account"]["handle"], &shown["connected"]), (&json!("cara"), &json!(true)));
    }

    #[tokio::test]
    async fn bad_input() {
        let (s, _) = server().await;
        crate::ops::provider::paths(&s.nobody(), "auth.use_provider").await;
    }
}

mod demo {
    use std::time::Duration;

    use serde_json::json;

    use crate::server::{Options, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
        let nobody = s.nobody().at("stroopwafel");
        // Whoever can be picked is somebody, and in a workspace. Noor has left, and Vera is only at the other one.
        let people = nobody.call("server.info", nothing()).await["demo"].clone();
        assert_eq!(people[0], json!({"id": 1, "handle": "sanne", "name": "Sanne de Vries", "role": "owner"}));
        assert_eq!(people.as_array().unwrap().len(), 11);
        for person in people.as_array().unwrap() {
            let (account, _, client) = nobody.sign_in("auth.demo", json!({"handle": person["handle"]})).await;
            assert_eq!(account["name"], person["name"]);
            let client = client.at(if account["handle"] == "vera" { "canal-rowing" } else { "stroopwafel" });
            let user = client.call("client.boot", nothing()).await["me"]["user"].clone();
            assert_eq!((&user["id"], &user["handle"]), (&person["id"], &person["handle"]));
        }
        // Nobody can show the passkeys there are, so every session is fresh.
        let (_, _, sanne) = nobody.sign_in("auth.demo", json!({"handle": "@Sanne"})).await;
        s.clock().advance(Duration::from_secs(3600));
        sanne.call("account.sign_in_link", json!({"account": "daan"})).await;
        let (_, _, sanne) = crate::signing_in::another(&sanne, "One").await;
        s.clock().advance(Duration::from_secs(3600));
        sanne.call("passkey.start", nothing()).await;
        // Nor do they work at another address there.
        assert_eq!(nobody.with("host", "127.0.0.1").fails("auth.demo", json!({"handle": "sanne"})).await.status, 400);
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
        assert_eq!(s.nobody().fails("auth.demo", json!({"handle": "deploys-bot"})).await.status, 404);
        let e = s.nobody().fails("auth.demo", json!({"handle": "no handle"})).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("handle")));
        for wrong in [nothing(), json!({"handle": 1}), json!({"handle": "sanne", "name": "x"})] {
            assert_eq!(s.nobody().fails("auth.demo", wrong).await.code, "invalid");
        }
    }
}

mod logout {
    use axum::http::Method;
    use moot_api::May;
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{Client, TestServer, nothing};

    /// Signs out: the `Set-Cookie` of the answer. The files that the browser keeps go too.
    async fn sign_out(client: &Client) -> String {
        let res = client.raw(client.request(Method::POST, "/api/v1/auth.logout").json(&nothing())).await;
        assert_eq!(res.status(), 200);
        let cookie = res.headers()["set-cookie"].to_str().unwrap().to_string();
        assert_eq!(res.headers()["clear-site-data"], "\"cache\"");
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
        let name = format!("moot_session_{}", s.addr.port());
        assert_eq!(sign_out(&ada).await, format!("{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"));

        // The cookie is worth nothing, also to who kept it.
        for op in ["client.boot", "auth.logout"] {
            let e = ada.fails(op, nothing()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
        }
        other.call("client.boot", nothing()).await;
        token.call("client.boot", nothing()).await;
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");

        let other = other.clone().with_secure_cookie(&other.secret()).with("x-forwarded-proto", "https");
        assert_eq!(sign_out(&other).await, "__Host-moot_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure");
    }

    /// A program ends its own token. The browsers and the links are not its own.
    #[tokio::test]
    async fn with_a_token() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        s.sign_in_token(&ada).await;
        for may in [May::Read, May::Manage] {
            let (token, other) = (ada.with_server_token(may).await, ada.with_server_token(may).await);
            let res = token.raw(token.request(Method::POST, "/api/v1/auth.logout").json(&nothing())).await;
            assert_eq!((res.status().as_u16(), res.headers().get("set-cookie")), (200, None));
            assert_eq!(token.fails("account.show", nothing()).await.status, 401);
            other.call("account.show", nothing()).await;
        }
        ada.call("client.boot", nothing()).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM links").await, 1);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (client, status, message) in [
            (s.nobody(), 401, "Sign in to go on."),
            // One of a workspace is nobody here.
            (ada.with_token().await, 401, "Sign in to go on."),
            (s.bot("bot").await, 401, "Sign in to go on."),
        ] {
            let e = client.fails("auth.logout", nothing()).await;
            assert_eq!((e.status, e.message.as_str()), (status, message));
        }
        ada.call("client.boot", nothing()).await;
    }
}

mod list_sessions {
    use std::time::Duration;

    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::server::{TestServer, nothing};
    use crate::signing_in::{another, sign_in};

    const HOUR: Duration = Duration::from_secs(3600);

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let start = s.clock().now().0;
        s.member("ben").await.with_session().await;
        let (key, made, ada) = another(&s.member("ada").await, "Mine").await;
        s.clock().advance(HOUR);
        let phone = sign_in(&s.nobody().with("user-agent", "Firefox"), &key).await;
        s.clock().advance(HOUR);
        let now = s.clock().now().0;
        let list = async |client: &crate::server::Client| client.call("auth.list_sessions", nothing()).await;
        let one = |id: &Value, agent: &str, created: i64, used: i64, current: bool| {
            json!({
                "id": id, "user_agent": agent, "passkey_id": made["id"], "created_at": created, "last_used_at": used,
                "current": current,
            })
        };
        // The one that asks is used by asking, and that is noted right after it.
        let first = list(&ada).await;
        assert_eq!((&first["count"], &first["limit"], &first["truncated"]), (&json!(2), &json!(50), &json!(false)));
        let ids: Vec<_> = first["items"].as_array().unwrap().iter().map(|one| one["id"].clone()).collect();
        let items = [
            one(&ids[0], "Firefox", start + 3_600_000, start + 3_600_000, false),
            one(&ids[1], "a test", start, start, true),
        ];
        assert_eq!(first["items"], json!(items));
        // Last used first, and it is about the one that asks.
        let items = [
            one(&ids[1], "a test", start, now, false),
            one(&ids[0], "Firefox", start + 3_600_000, start + 3_600_000, true),
        ];
        assert_eq!(list(&phone).await["items"], json!(items));

        // One that nobody used for 90 days is not there any more.
        s.clock().advance(HOUR * 24 * 89);
        list(&phone).await;
        s.clock().advance(HOUR * 24 * 2);
        let left = list(&phone).await;
        assert_eq!((&left["count"], &left["items"][0]["id"]), (&json!(1), &ids[0]));
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for client in [s.nobody(), s.owner().with_token().await, s.bot("bot").await] {
            assert_eq!(client.fails("auth.list_sessions", nothing()).await.status, 401);
        }
    }
}

mod revoke_session {
    use axum::http::Method;
    use moot_server::store::newest_seq;
    use serde_json::{Value, json};

    use crate::server::{Client, TestServer, nothing};

    async fn own(client: &Client) -> Value {
        let all = client.call("auth.list_sessions", nothing()).await;
        let current = all["items"].as_array().unwrap().iter().find(|one| one["current"] == true);
        json!({"session_id": current.unwrap()["id"]})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        s.workspace("other").await.member("ada").await;
        let (lost, kept) = (ada.with_session().await, ada.with_session().await);
        assert_eq!(ada.call("auth.revoke_session", own(&lost).await).await, json!({}));
        for place in ["test", "other"] {
            assert_eq!(lost.at(place).fails("client.boot", nothing()).await.status, 401);
            kept.at(place).call("client.boot", nothing()).await;
        }

        // The one that asks: as signing out, so the browser throws its cookie away. Also when the call would send it again.
        s.clock().advance(std::time::Duration::from_secs(3601));
        let request = ada.request(Method::POST, "/api/v1/auth.revoke_session").json(&own(&kept).await);
        let res = ada.raw(request).await;
        assert!(!res.headers()["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
        assert!(!res.headers().contains_key("clear-site-data"), "it is another browser that signs out");
        let request = ada.request(Method::POST, "/api/v1/auth.revoke_session").json(&own(&ada).await);
        let res = ada.raw(request).await;
        let gone = format!("moot_session_{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0", s.addr.port());
        assert_eq!(res.headers()["set-cookie"], *gone);
        assert_eq!(res.headers()["clear-site-data"], "\"cache\"");
        assert_eq!(ada.fails("client.boot", nothing()).await.status, 401);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for client in [s.nobody(), s.owner().with_token().await, s.bot("bot").await] {
            assert_eq!(client.fails("auth.revoke_session", own(&ada).await).await.status, 401);
        }
        // That of somebody else is not there, whoever asks.
        let none = s.owner().fails("auth.revoke_session", json!({"session_id": 999})).await;
        assert_eq!((none.status, none.code.as_str()), (404, "not_found"));
        for client in [s.owner(), s.admin("ben").await] {
            assert_eq!(client.fails("auth.revoke_session", own(&ada).await).await, none);
        }
        ada.call("client.boot", nothing()).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for wrong in [nothing(), json!({"session_id": "1"}), json!({"session_id": 1, "all": true})] {
            assert_eq!(ada.fails("auth.revoke_session", wrong).await.code, "invalid");
        }
        for id in [0, -1] {
            assert_eq!(ada.fails("auth.revoke_session", json!({"session_id": id})).await.status, 404);
        }
        ada.call("client.boot", nothing()).await;
    }
}
