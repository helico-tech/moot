use serde_json::Value;

use crate::server::{TestServer, nothing};

/// Whoever has no session, also with a token.
async fn refused_without_a_session(id: &str, input: Value) {
    let s = TestServer::start().await;
    for client in [s.nobody(), s.owner().with_token().await, s.bot("bot").await] {
        let e = client.fails(id, input.clone()).await;
        assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
    }
    // Who is out of a workspace still has their account.
    s.gone("gus").await.call("passkey.list", nothing()).await;
}

mod create {
    use moot_api::May;
    use serde_json::json;

    use crate::ops::is;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::another;

    /// Only a browser can: whoever asks hears where. The page itself is in `allow.rs`.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, cara) = (s.member("ada").await, s.outside("cara", false).await);
        for (client, input, lines) in
            [(cara, nothing(), json!([])), (ada, json!({"name": "Safari on Mac"}), json!(["“Safari on Mac”"]))]
        {
            let asked = client.needs_a_yes("passkey.create", input).await;
            assert_eq!((&asked["about"]["workspace"], &asked["about"]["lines"]), (&json!(null), &lines));
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM passkeys").await, 0);
    }

    #[tokio::test]
    async fn refused() {
        super::refused_without_a_session("passkey.create", nothing()).await;
        let s = TestServer::start().await;
        // A program needs one that may manage, and then a person makes it on their page.
        let bea = s.member("bea").await;
        crate::ops::needs_another_key(bea.with_server_token(May::Write).await.fails("passkey.create", nothing()).await);
        bea.with_server_token(May::Manage).await.needs_a_yes("passkey.create", nothing()).await;
        let mut ada = s.member("ada").await;
        for i in 0..20 {
            ada = another(&ada, &format!("Number {i}")).await.2;
        }
        is(ada.fails("passkey.create", nothing()).await, 409, "You have 20 passkeys already. Remove one first.");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let e = s.owner().fails("passkey.create", json!({"name": "x".repeat(81)})).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("name")));
        assert_eq!(s.owner().fails("passkey.create", json!({"credential": {}})).await.code, "invalid");
    }
}

mod start {
    use serde_json::json;

    use crate::server::{TestServer, nothing};
    use crate::signing_in::another;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (_, _, ada) = another(&ada, "First").await;
        let start = ada.call("passkey.start", nothing()).await;
        let options = start["options"]["publicKey"].as_object().unwrap();
        assert_eq!(options["rp"], json!({"id": "localhost", "name": "moot"}));
        // A browser has one list for all ports of `localhost`.
        let name = format!("ada (localhost:{})", s.addr.port());
        assert_eq!((&options["user"]["name"], &options["user"]["displayName"]), (&json!(name), &json!("ada")));
        // One that the browser finds by itself, and that asks for a finger, a face or a PIN.
        let want = &options["authenticatorSelection"];
        assert_eq!(want["residentKey"], "required");
        assert_eq!((&want["requireResidentKey"], &want["userVerification"]), (&json!(true), &json!("required")));
        assert_eq!((&options["attestation"], options.get("extensions")), (&json!("none"), None));
        // Not on a device that has one.
        let have = options["excludeCredentials"].as_array().unwrap();
        let first = "SELECT json_array(hex(credential_id), length(credential_id)) FROM passkeys";
        assert_eq!((have.len(), s.ask_server(first).await[1].as_i64()), (1, Some(16)));
        // Nothing is stored before the finish.
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM passkeys").await, 1);
    }

    #[tokio::test]
    async fn refused() {
        super::refused_without_a_session("passkey.start", nothing()).await;
        let s = TestServer::start().await;
        let mut ada = s.member("ada").await;
        for i in 0..19 {
            ada = another(&ada, &format!("Number {i}")).await.2;
        }
        // The twentieth, twice at once: there is room for one.
        let starts = [ada.call("passkey.start", nothing()).await, ada.call("passkey.start", nothing()).await];
        let [one, two] = starts.map(|start| {
            let credential = crate::passkey::Passkey::make(&start, &crate::signing_in::origin(&ada)).1;
            json!({"attempt": start["attempt"], "credential": credential})
        });
        let (_, _, ada) = ada.sign_in("passkey.finish", one).await;
        let full = "You have 20 passkeys already. Remove one first.";
        for e in [ada.fails("passkey.finish", two).await, ada.fails("passkey.start", nothing()).await] {
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", full));
        }
    }
}

mod finish {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::passkey::Passkey;
    use crate::samples::sample;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::{another, origin, sign_in};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (key, made, ada) = another(&ada, " Safari  on Mac ").await;
        let now = s.clock().now();
        let expected = json!({
            "id": 1, "name": "Safari on Mac", "current": true, "host": "localhost", "works_here": true,
            "created_at": now, "last_used_at": now,
        });
        assert_eq!(made, expected);
        assert_eq!(s.ask_server("SELECT json_array(passkey_id) FROM sessions WHERE account_id = 2").await, json!([1]));
        assert_eq!(sign_in(&s.nobody(), &key).await.account, ada.account);
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
        // Without a name.
        let start = ada.call("passkey.start", nothing()).await;
        let input = json!({"attempt": start["attempt"], "credential": Passkey::make(&start, &origin(&ada)).1});
        assert_eq!(ada.sign_in("passkey.finish", input).await.0["name"], "Passkey");
    }

    #[tokio::test]
    async fn refused() {
        super::refused_without_a_session("passkey.finish", sample("passkey.finish")).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let start = ada.call("passkey.start", nothing()).await;
        let good = json!({
            "attempt": start["attempt"], "credential": Passkey::make(&start, &origin(&ada)).1, "name": "é".repeat(80),
        });
        let with = |field: &str, value| {
            let mut input = good.clone();
            input[field] = value;
            input
        };
        for (field, value) in
            [("name", json!("")), ("name", json!("é".repeat(81))), ("credential", json!({"id": "x".repeat(16 * 1024)}))]
        {
            let e = ada.fails("passkey.finish", with(field, value)).await;
            assert_eq!((e.status, e.field.as_deref()), (400, Some(field)));
        }
        for wrong in [nothing(), with("credential", json!("text")), with("host", json!("localhost"))] {
            assert_eq!(ada.fails("passkey.finish", wrong).await.code, "invalid");
        }
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM passkeys").await, 0);
        // The attempt is still there.
        ada.sign_in("passkey.finish", good).await;
    }
}

mod list {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::server::{Options, TestServer, nothing};
    use crate::signing_in::{another, sign_in, with_link};

    #[tokio::test]
    async fn works() {
        let s = TestServer::with(Options { url: Some("https://chat.example.com".into()), ..Default::default() }).await;
        let named = s.nobody().with("host", "chat.example.com");
        let ada = s.member("ada").await;
        another(&s.member("ben").await, "His").await;
        assert_eq!(ada.call("passkey.list", nothing()).await["items"], json!([]));
        let (old, _, local) = another(&ada, "Old").await;
        s.clock().advance(Duration::from_secs(1));
        let (_, _, there) = another(&with_link(&s, &named, &ada).await, "New").await;
        let short = |list: Value| {
            assert_eq!((&list["count"], &list["truncated"]), (&json!(2), &json!(false)));
            let one = |p: &Value| json!([p["name"], p["host"], p["works_here"], p["current"]]);
            json!(list["items"].as_array().unwrap().iter().map(one).collect::<Vec<_>>())
        };
        let list = short(there.call("passkey.list", nothing()).await);
        assert_eq!(list, json!([["New", "chat.example.com", true, true], ["Old", "localhost", false, false]]));
        // Last used first.
        s.clock().advance(Duration::from_secs(1));
        let local = sign_in(&local, &old).await;
        let list = short(local.call("passkey.list", nothing()).await);
        assert_eq!(list, json!([["Old", "localhost", true, true], ["New", "chat.example.com", false, false]]));
        // Who came in with a link used none.
        let linked = with_link(&s, &s.nobody(), &ada).await;
        let list = linked.call("passkey.list", nothing()).await;
        assert!(list["items"].as_array().unwrap().iter().all(|one| one["current"] == false));
    }

    #[tokio::test]
    async fn refused() {
        super::refused_without_a_session("passkey.list", nothing()).await;
    }
}

mod update {
    use serde_json::json;

    use crate::samples::sample;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::another;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (_, mut made, ada) = another(&s.member("ada").await, "Mine").await;
        let renamed = ada.call("passkey.update", json!({"passkey_id": made["id"], "name": " The  old one"})).await;
        made["name"] = json!("The old one");
        assert_eq!(renamed, made);
        assert_eq!(ada.call("passkey.list", nothing()).await["items"], json!([made]));
    }

    #[tokio::test]
    async fn refused() {
        super::refused_without_a_session("passkey.update", sample("passkey.update")).await;
        let s = TestServer::start().await;
        let (_, hers, ada) = another(&s.member("ada").await, "Mine").await;
        // One of somebody else is one that is not there, for the server admin too.
        let none = s.owner().fails("passkey.update", json!({"passkey_id": 999, "name": "Mine now"})).await;
        assert_eq!((none.status, none.message.as_str()), (404, "You have no such passkey."));
        let e = s.owner().fails("passkey.update", json!({"passkey_id": hers["id"], "name": "Mine now"})).await;
        assert_eq!(e, none);
        assert_eq!(ada.call("passkey.list", nothing()).await["items"][0]["name"], "Mine");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (_, _, ada) = another(&s.member("ada").await, "Mine").await;
        for (name, message) in [("", "Enter a name."), (&"é".repeat(81), "Use at most 80 characters.")] {
            let e = ada.fails("passkey.update", json!({"passkey_id": 1, "name": name})).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some("name")));
        }
        for wrong in [nothing(), json!({"passkey_id": 1}), json!({"passkey_id": "1", "name": "x"})] {
            assert_eq!(ada.fails("passkey.update", wrong).await.code, "invalid");
        }
    }
}

mod delete {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::samples::sample;
    use crate::server::{Options, TestServer, nothing};
    use crate::signing_in::{another, sign_in, with_link};

    const LAST: &str = "This is your last passkey here. Add another one first.";

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let (phone, one, ada) = another(&ada, "Phone").await;
        let (laptop, two, ada) = another(&ada, "Laptop").await;
        let (on_phone, on_laptop) = (sign_in(&s.nobody(), &phone).await, sign_in(&s.nobody(), &laptop).await);
        let linked = with_link(&s, &s.nobody(), &ada).await;
        // Whoever has the phone can use a link in the browser that they opened with it.
        let hidden = with_link(&s, &sign_in(&s.nobody(), &phone).await, &ada).await;
        let token = ada.with_token().await;
        s.sign_in_token(&ada).await;
        s.sign_in_token(&s.owner()).await;
        // Its own session stays, though it was opened with it.
        let again = sign_in(&s.nobody(), &phone).await;
        again.call("passkey.delete", json!({"passkey_id": one["id"]})).await;
        for client in [&on_phone, &on_laptop, &linked, &hidden, &ada] {
            assert_eq!(client.fails("client.boot", nothing()).await.status, 401);
        }
        for client in [&again, &token, &s.owner()] {
            client.call("client.boot", nothing()).await;
        }
        let left = again.call("passkey.list", nothing()).await;
        assert_eq!((&left["count"], &left["items"][0]["id"]), (&json!(1), &two["id"]));
        // Nobody else's link.
        assert_eq!(s.ask_server("SELECT json_group_array(account_id) FROM links").await, json!([1]));
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "it writes no event");
    }

    /// Else nobody could sign in here any more.
    #[tokio::test]
    async fn one_that_works_here_is_left() {
        let s = TestServer::with(Options { url: Some("https://chat.example.com".into()), ..Default::default() }).await;
        let named = s.nobody().with("host", "chat.example.com");
        let ada = s.member("ada").await;
        let (_, old, local) = another(&ada, "Old").await;
        let input = json!({"passkey_id": old["id"]});
        let there = with_link(&s, &named, &ada).await;
        // The only one that works here, and one of another name with none of this one.
        for client in [&local, &there] {
            let e = client.fails("passkey.delete", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", LAST));
        }
        let (_, new, there) = another(&there, "New").await;
        assert_eq!(there.fails("passkey.delete", json!({"passkey_id": new["id"]})).await.message, LAST);
        there.call("passkey.delete", input).await;
        assert_eq!(there.call("passkey.list", nothing()).await["count"], 1);
    }

    #[tokio::test]
    async fn refused() {
        super::refused_without_a_session("passkey.delete", sample("passkey.delete")).await;
        let s = TestServer::start().await;
        let (_, one, ada) = another(&s.member("ada").await, "One").await;
        let (_, _, ada) = another(&ada, "Two").await;
        let (_, _, olga) = another(&s.owner(), "Hers").await;
        let none = olga.fails("passkey.delete", json!({"passkey_id": 999})).await;
        assert_eq!((none.status, none.message.as_str()), (404, "You have no such passkey."));
        assert_eq!(olga.fails("passkey.delete", json!({"passkey_id": one["id"]})).await, none);
        assert_eq!(ada.call("passkey.list", nothing()).await["count"], 2);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        for wrong in [nothing(), json!({"passkey_id": "1"}), json!({"passkey_id": 1, "force": true})] {
            assert_eq!(s.owner().fails("passkey.delete", wrong).await.code, "invalid");
        }
    }
}
