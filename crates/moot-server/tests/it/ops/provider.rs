mod connect {
    use crate::ops::is;
    use crate::provider::{server, through, with_a_passkey};
    use crate::server::{TestServer, nothing};

    /// Only a browser can go there: whoever asks hears where. The page itself is in `allow.rs`.
    #[tokio::test]
    async fn works() {
        let (s, small) = server().await;
        let ben = with_a_passkey(&s, "ben").await;
        for _ in 0..2 {
            let asked = ben.needs_a_yes("provider.connect", nothing()).await;
            assert_eq!(asked["about"]["lines"], serde_json::json!(["Stroopwafel ID"]));
        }
        assert_eq!(ben.call("account.show", nothing()).await["connected"], false);
        through(&small, &ben, "provider.start", nothing(), "9").await;
        is(ben.fails("provider.connect", nothing()).await, 409, "Your account is connected already.");
    }

    #[tokio::test]
    async fn refused() {
        let (s, _) = server().await;
        for client in [s.nobody(), s.owner().with_token().await] {
            is(client.fails("provider.connect", nothing()).await, 401, "Sign in to go on.");
        }
        let without = TestServer::start().await;
        is(without.owner().fails("provider.connect", nothing()).await, 404, "This server has no login provider.");
    }

    #[tokio::test]
    async fn bad_input() {
        crate::ops::no_such_question("provider.connect").await;
        let (s, _) = server().await;
        assert_eq!(s.owner().fails("provider.connect", serde_json::json!({"to": "/"})).await.code, "invalid");
    }
}

mod start {
    use serde_json::json;

    use crate::provider::{new_person, server, through, with_a_passkey};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let (s, small) = server().await;
        let ben = with_a_passkey(&s, "ben").await;
        assert_eq!(ben.call("account.show", nothing()).await["connected"], false);
        let (to, _) = through(&small, &ben, "provider.start", json!({"to": "/test/settings/account"}), "9").await;
        assert_eq!(to, "/test/settings/account");
        // The session is the one it was, and so is the passkey.
        assert_eq!(ben.call("account.show", nothing()).await["connected"], true);
        assert_eq!(ben.call("passkey.list", nothing()).await["count"], 1);
        assert_eq!(through(&small, &s.nobody(), "auth.use_provider", nothing(), "9").await.0, "/");
        let e = ben.fails("provider.start", nothing()).await;
        assert_eq!((e.status, e.message.as_str()), (409, "Your account is connected already."));
    }

    #[tokio::test]
    async fn refused() {
        let (s, small) = server().await;
        let cara = new_person(&s, &small, "cara", "7").await;
        for client in [s.nobody(), s.owner().with_token().await] {
            assert_eq!(client.fails("provider.start", nothing()).await.status, 401);
        }
        let ben = with_a_passkey(&s, "ben").await;
        s.clock().advance(std::time::Duration::from_secs(660));
        let e = ben.fails("provider.start", nothing()).await;
        assert_eq!((e.status, e.prove.as_deref()), (403, Some("passkey")));
        let e = cara.fails("provider.start", nothing()).await;
        assert_eq!((e.status, e.prove.as_deref()), (403, Some("provider")));
        let e = TestServer::start().await.owner().fails("provider.start", nothing()).await;
        assert_eq!((e.status, e.message.as_str()), (404, "This server has no login provider."));
    }

    #[tokio::test]
    async fn bad_input() {
        let (s, _) = server().await;
        crate::ops::provider::paths(&s.owner(), "provider.start").await;
    }
}

mod again {
    use serde_json::json;

    use crate::provider::{new_person, server, through, with_a_passkey};
    use crate::server::nothing;

    #[tokio::test]
    async fn works() {
        let (s, small) = server().await;
        let cara = new_person(&s, &small, "cara", "7").await;
        s.clock().advance(std::time::Duration::from_secs(660));
        assert_eq!(cara.fails("account.sign_in_link", nothing()).await.prove.as_deref(), Some("provider"));
        let (to, cara) = through(&small, &cara, "provider.again", json!({"to": "/test/settings/tokens"}), "7").await;
        assert_eq!(to, "/test/settings/tokens");
        cara.call("account.sign_in_link", nothing()).await;
    }

    #[tokio::test]
    async fn refused() {
        let (s, _) = server().await;
        for client in [s.nobody(), s.owner().with_token().await] {
            assert_eq!(client.fails("provider.again", nothing()).await.status, 401);
        }
        // Who has something better to show, and who has nothing there.
        let e = with_a_passkey(&s, "ben").await.fails("provider.again", nothing()).await;
        assert_eq!((e.status, e.prove.as_deref()), (403, Some("passkey")));
        let e = s.owner().fails("provider.again", nothing()).await;
        assert_eq!((e.status, e.message.as_str()), (409, "Your account is not connected."));
    }

    #[tokio::test]
    async fn bad_input() {
        let (s, small) = server().await;
        let cara = new_person(&s, &small, "cara", "7").await;
        crate::ops::provider::paths(&cara, "provider.again").await;
    }
}

mod disconnect {
    use serde_json::json;

    use crate::provider::{new_person, server, through, with_a_passkey};
    use crate::server::nothing;

    #[tokio::test]
    async fn works() {
        let (s, small) = server().await;
        let ben = with_a_passkey(&s, "ben").await;
        // It is not connected, and nothing happens.
        let other = ben.with_session().await;
        ben.call("provider.disconnect", nothing()).await;
        other.call("account.show", nothing()).await;
        through(&small, &ben, "provider.start", nothing(), "9").await;
        let link = ben.call("account.sign_in_link", nothing()).await["url"].as_str().unwrap().to_string();

        ben.call("provider.disconnect", nothing()).await;
        assert_eq!(ben.call("account.show", nothing()).await["connected"], false);
        // As after a passkey is removed: every other browser is out, and so is a link that waits.
        assert_eq!(other.fails("account.show", nothing()).await.status, 401);
        let token = json!({"token": link.split_once('#').unwrap().1});
        assert_eq!(s.nobody().fails("auth.use_link", token).await.status, 404);
        let to = through(&small, &s.nobody(), "auth.use_provider", nothing(), "9").await.0;
        assert_eq!(to, "/login?provider=unknown");
    }

    #[tokio::test]
    async fn refused() {
        let (s, small) = server().await;
        for client in [s.nobody(), s.owner().with_token().await] {
            assert_eq!(client.fails("provider.disconnect", nothing()).await.status, 401);
        }
        let cara = new_person(&s, &small, "cara", "7").await;
        let e = cara.fails("provider.disconnect", nothing()).await;
        assert_eq!((e.status, e.message.as_str()), (409, "Make a passkey first."));
        assert_eq!(cara.call("account.show", nothing()).await["connected"], true);
        let ben = with_a_passkey(&s, "ben").await;
        let ben = through(&small, &ben, "provider.start", nothing(), "9").await.1;
        s.clock().advance(std::time::Duration::from_secs(660));
        let e = ben.fails("provider.disconnect", nothing()).await;
        assert_eq!((e.status, e.prove.as_deref()), (403, Some("passkey")));
    }

    #[tokio::test]
    async fn bad_input() {
        crate::ops::no_such_question("provider.disconnect").await;
    }
}

/// Where one can come back to: only to this server.
pub async fn paths(client: &crate::server::Client, op: &str) {
    use serde_json::json;
    for to in [
        "",
        "test",
        "//evil.example",
        "/\\evil.example",
        "https://evil.example",
        "/a b",
        "/a\r\nSet-Cookie: x=y",
        "/a#b",
        "/é",
        &format!("/{}", "a".repeat(1000)),
    ] {
        let e = client.fails(op, json!({"to": to})).await;
        let why = "Write a path of this server, such as /.";
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some("to")), "{to:?}");
    }
    client.call(op, json!({"to": format!("/{}", "a".repeat(999))})).await;
}
