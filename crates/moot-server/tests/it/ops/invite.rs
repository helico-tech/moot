use std::time::Duration;

const DAY: Duration = Duration::from_secs(86_400);

mod create {
    use serde_json::json;

    use super::DAY;
    use crate::access::NO_WORKSPACE;
    use crate::ops::{is, needs_another_key};
    use crate::server::{Options, TestServer, nothing};
    use crate::signing_in::meanwhile;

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
    /// Else somebody who is taken out keeps a way back in, as somebody new.
    #[tokio::test]
    async fn somebody_who_is_out_meanwhile() {
        let s = TestServer::start().await;
        let ben = s.member("ben").await;
        let out = "UPDATE users SET deactivated_at = 1 WHERE handle = 'ben'";
        is(meanwhile(&s.app.store, &ben, "invite.create", nothing(), out).await, 404, NO_WORKSPACE);
        assert_eq!(s.ask("SELECT json(count(*)) FROM invites").await, 0);
    }

    #[tokio::test]
    async fn the_address_in_the_link() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let start = |made: serde_json::Value| made["url"].as_str().unwrap().split_once('#').unwrap().0.to_string();
        let here = format!("http://localhost:{}/test/invite", s.addr.port());
        assert_eq!(start(olga.call("invite.create", nothing()).await), here);
        // Whoever opened a link to another one could not come in there.
        let there = olga.clone().with("host", "chat.example.com:8484").with_cookie(&olga.secret());
        let e = there.fails("invite.create", nothing()).await;
        assert!(e.status == 400 && e.message.starts_with("Passkeys do not work at this address."), "{}", e.message);

        // It does not matter then how whoever makes it got here.
        let url = Some("https://chat.example.com".to_string());
        let s = TestServer::with(Options { url, ..Default::default() }).await;
        assert_eq!(start(s.owner().call("invite.create", nothing()).await), "https://chat.example.com/test/invite");
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await.keeping();
        is(s.bot("bot").await.fails("invite.create", nothing()).await, 403, "A bot cannot do this.");
        for client in [ada.with_token().await, s.owner().with_token().await] {
            // Said before anything about the input.
            for input in [nothing(), json!({"days": 0})] {
                let e = client.fails("invite.create", input).await;
                needs_another_key(e);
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
            ("days", 0, "days is 1 to 30."),
            ("days", 31, "days is 1 to 30."),
            ("max_uses", 0, "max_uses is 1 to 100."),
            ("max_uses", 101, "max_uses is 1 to 100."),
        ] {
            let e = olga.fails("invite.create", json!({field: value})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (400, "invalid", message, Some(field)));
        }
        for (wrong, field) in [
            (json!({"days": -1}), "days"),
            (json!({"days": 1.5}), "days"),
            (json!({"max_uses": "10"}), "max_uses"),
            (json!({"uses": 0}), "uses"),
        ] {
            let e = olga.fails("invite.create", wrong).await;
            assert_eq!((e.code.as_str(), e.field.as_deref()), ("invalid", Some(field)));
        }
        assert_eq!(olga.call("invite.list", nothing()).await["count"], 0);
        olga.invite(json!({"days": 30, "max_uses": 100})).await;
    }
}

mod list {
    use serde_json::{Value, json};

    use super::DAY;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::come_in;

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
        let join = |token: &str, handle: &str| json!({"token": token, "handle": handle, "name": handle});
        come_in(&s.nobody(), "invite", join(&token, "dan")).await;
        let twice = ben.call("invite.create", json!({"max_uses": 2})).await;
        let token = twice["url"].as_str().unwrap().split_once('#').unwrap().1;
        come_in(&s.nobody(), "invite", join(token, "eve")).await;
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
            let e = s.nobody().fails("invite.show", s.link(&token)).await;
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
        assert_eq!(s.nobody().fails("invite.show", s.link(&old)).await.message, "This invite has expired.");
    }

    #[tokio::test]
    async fn the_displayed_year_is_not_a_change_to_the_invite() {
        use moot_api::{May, RevokeInvite, Role, Time};
        use moot_server::identity::{Caller, Key};
        use moot_server::invitations::asks::revoke;

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let caller = Caller::new(ada.id, s.app.id, Role::Member, Key::Token(1), May::Manage, None);
        let midnight = 1_798_761_600_000; // 1 January 2027, UTC
        let (before, after) = s
            .app
            .store
            .write(move |tx, _| {
                let made = Time(midnight - 86_400_000);
                let expires = Time(midnight + 86_400_000);
                let invite = moot_server::store::add_invite(tx, &[0; 32], caller.id, made, expires, 10)?;
                let input = RevokeInvite { invite_id: invite.id, sure: true };
                Ok((
                    revoke(tx, &caller, input.clone(), Time(midnight - 1))?,
                    revoke(tx, &caller, input, Time(midnight))?,
                ))
            })
            .await
            .unwrap();
        assert_ne!(before.lines, after.lines);
        assert_eq!(before.seen(), after.seen());
    }

    #[tokio::test]
    async fn a_delayed_revoke_cannot_cancel_a_replacement_after_cleanup() {
        let s = TestServer::start().await;
        let owner = s.owner();
        let first = owner.call("invite.create", nothing()).await;
        let old = owner.call("invite.create", nothing()).await;
        let cancel = json!({"invite_id": old["invite"]["id"]});
        owner.call("invite.revoke", cancel.clone()).await;
        s.clock().advance(30 * DAY);
        let now = s.clock().now();
        s.app.store.write(move |tx, out| moot_server::store::clean_up(tx, out, now)).await.unwrap();
        let new = owner.call("invite.create", nothing()).await;
        let id = |made: &serde_json::Value| made["invite"]["id"].as_i64().unwrap();
        assert!(id(&first) < id(&old) && id(&old) < id(&new));
        assert_eq!(owner.fails("invite.revoke", cancel).await.status, 404);
        assert_eq!(owner.call("invite.list", nothing()).await["items"], json!([new["invite"]]));
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let (ada, cara) = (s.member("ada").await, s.member("cara").await);
        let token = ada.invite(nothing()).await;
        // Another's, and one that never was.
        for (client, id) in [(&cara, 1), (&ada, 99), (&s.owner(), 2)] {
            let e = client.fails("invite.revoke", json!({"invite_id": id})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str());
            assert_eq!(got, (404, "not_found", "That invite doesn’t exist."), "{id}");
        }
        s.nobody().call("invite.show", s.link(&token)).await;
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
    use crate::server::{Options, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let made = ada.call("invite.create", json!({"days": 1})).await;
        let token = made["url"].as_str().unwrap().split_once('#').unwrap().1;
        let input = s.link(token);
        let shown = json!({
            "workspace_name": "Test", "invited_by_name": "ada", "expires_at": made["invite"]["expires_at"], "me": "none",
        });
        let (cara, gus, dan) =
            (s.workspace("other").await.member("cara").await, s.gone("gus").await, s.member("dan").await);
        for client in [&s.nobody(), &s.bot("bot").await, &cara.at("test")] {
            assert_eq!(client.call("invite.show", input.clone()).await, shown);
        }
        // Who is in it, or was, is told so.
        for (client, me) in [(&ada, "in"), (&gus, "out")] {
            assert_eq!(client.call("invite.show", input.clone()).await["me"], me);
        }
        // Looking uses nothing up.
        assert_eq!(s.owner().call("invite.list", nothing()).await["items"][0]["uses"], 0);
        // Until the last moment.
        s.clock().advance(DAY - Duration::from_millis(1));
        s.nobody().call("invite.show", input.clone()).await;
        s.clock().advance(Duration::from_millis(1));
        for client in [&s.nobody(), &cara.at("test"), &gus] {
            let e = client.fails("invite.show", input.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (410, "gone", "This invite has expired."));
        }
        // To who is in it that makes no difference.
        assert_eq!(dan.call("invite.show", input).await["me"], "in");
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let token = s.owner().invite(nothing()).await;
        // Neither a wrong one, nor part of the right one, nor a setup link.
        for wrong in ["nothing", &token[..42], &format!("{token}x"), &s.setup_token().await] {
            let e = s.nobody().fails("invite.show", s.link(wrong)).await;
            let got = (e.status, e.code.as_str(), e.message.as_str());
            assert_eq!(got, (404, "not_found", "This invite link doesn’t work."), "{wrong}");
        }
        for wrong in [nothing(), json!({"url": 1}), json!({"url": s.link(&token)["url"], "handle": "ben"})] {
            assert_eq!(s.nobody().fails("invite.show", wrong).await.code, "invalid");
        }
        super::only_links_of_this_server(&s.nobody(), "invite.show", &s, &token).await;
        // As one copies it from a message.
        let copied = format!(" {}\n", s.link(&token)["url"].as_str().unwrap());
        s.nobody().call("invite.show", json!({"url": copied})).await;
    }

    /// The address of a link is that of this server: what `MOOT_URL` says, or the one that was asked.
    #[tokio::test]
    async fn at_each_address_of_the_server() {
        let url = Some("https://chat.example.com".to_string());
        let s = TestServer::with(Options { url, ..Default::default() }).await;
        let token = s.member("ada").await.invite(nothing()).await;
        let port = s.addr.port();
        for link in [
            format!("https://chat.example.com/test/invite#{token}"),
            // TLS ends in front of it, and an address has no capitals.
            format!("http://Chat.Example.com:80/Test/invite#{token}"),
            format!("http://localhost:{port}/test/invite#{token}"),
        ] {
            assert_eq!(s.nobody().call("invite.show", json!({"url": link})).await["workspace_name"], "Test", "{link}");
        }
        let link = format!("http://127.0.0.1:{port}/test/invite#{token}");
        assert_eq!(s.nobody().fails("invite.show", json!({"url": link})).await.field.as_deref(), Some("url"));
    }
}

/// One of another server says so, and what is no invite link says what one looks like. None of them says the secret again.
async fn only_links_of_this_server(
    client: &crate::server::Client,
    op: &str,
    s: &crate::server::TestServer,
    token: &str,
) {
    let port = s.addr.port();
    let none = "This is no invite link. One looks like https://chat.example.com/harbour-bikes/invite#…";
    for (url, why) in [
        (
            format!("https://chat.b.example/test/invite#{token}"),
            "This link is for another server: https://chat.b.example.",
        ),
        ("http://localhost:1/test/invite#x".into(), "This link is for another server: http://localhost:1."),
        (
            format!("https://localhost:{port}@chat.b.example/test/invite#{token}"),
            "This link is for another server: https://chat.b.example.",
        ),
        ("".into(), none),
        (token.into(), none),
        (format!("/test/invite#{token}"), none),
        (format!("localhost:{port}/test/invite#{token}"), none),
        (format!("javascript://localhost:{port}/test/invite#{token}"), none),
        (format!("http://localhost:{port}/test/invite"), none),
        (format!("http://localhost:{port}/test/invite#"), none),
        (format!("http://localhost:{port}/invite#{token}"), none),
        (format!("http://localhost:{port}/test/c/1#{token}"), none),
        (format!("http://localhost:{port}/link#{token}"), none),
    ] {
        let e = client.fails(op, serde_json::json!({"url": url})).await;
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some("url")), "{url}");
    }
    // A workspace that is not there: word for word a secret that nobody has.
    let none = client.fails(op, s.link("nothing")).await;
    let nowhere = format!("http://localhost:{port}/nowhere/invite#{token}");
    let e = client.fails(op, serde_json::json!({"url": nowhere})).await;
    assert_eq!((e.status, e.message.as_str()), (404, "This invite link doesn’t work."));
    assert_eq!(e, none);
}

mod start {
    use serde_json::{Value, json};

    use super::DAY;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::come_in;

    fn input(token: &str, handle: &str) -> Value {
        json!({"token": token, "handle": handle, "name": "  Ben \t Okafor "})
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        let start = s.nobody().call("invite.start", input(&token, " @Ben")).await;
        let user = &start["options"]["publicKey"]["user"];
        let name = format!("ben (localhost:{})", s.addr.port());
        assert_eq!((&user["name"], &user["displayName"]), (&json!(name), &json!("Ben Okafor")));
        // Nobody is here yet, and nothing is used up.
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 1);
        assert_eq!(s.ask("SELECT json(uses) FROM invites").await, 0);
        s.nobody().call("invite.start", input(&token, "ben")).await;
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        // With a wrong token: what gets as far as that is good input.
        for (field, value) in [("name", &"é".repeat(80)), ("handle", &"a".repeat(32))] {
            let mut input = input("nothing", "ben");
            input[field] = json!(value);
            let e = s.nobody().fails("invite.start", input).await;
            assert_eq!((e.status, e.message.as_str()), (404, "This invite link doesn’t work."), "{field}: {value}");
        }
        let token = s.owner().invite(nothing()).await;
        for (field, value, message) in [
            ("name", " ", "Enter a name."),
            ("name", &"é".repeat(81), "Use at most 80 characters."),
            ("handle", "", "Enter a handle."),
            ("handle", "ben okafor", "Use letters, numbers, dots, dashes and underscores."),
            ("handle", "everyone", "That handle is taken."),
        ] {
            let mut input = input(&token, "ben");
            input[field] = json!(value);
            let e = s.nobody().fails("invite.start", input).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some(field)));
        }
        for wrong in [nothing(), json!({"token": token, "handle": "ben", "name": "Ben", "role": "owner"})] {
            assert_eq!(s.nobody().fails("invite.start", wrong).await.code, "invalid");
        }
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
        come_in(&s.nobody(), "invite", input(&used, "ben")).await;
        // They say the same when all of them would have expired.
        s.clock().advance(DAY);
        for (token, how) in [(used, "was already used"), (old, "has expired"), (cancelled, "was cancelled")] {
            // Said before anything about the handle.
            for (op, input) in [("invite.start", input(&token, "ben")), ("invite.show", s.link(&token))] {
                let e = s.nobody().fails(op, input).await;
                let got = (e.status, e.code.as_str(), e.message, e.field);
                assert_eq!(got, (410, "gone", format!("This invite {how}."), None));
            }
        }
        assert_eq!(s.nobody().fails("invite.start", input("nothing", "ben")).await.status, 404);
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
            let e = s.nobody().fails("invite.start", input(&token, handle)).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (409, "conflict", "That handle is taken. If it is yours, sign in.", Some("handle")));
        }
        assert!(hers.up_to_now().await.is_empty());
        come_in(&s.nobody(), "invite", input(&token, "ben")).await;
    }
}

mod finish {
    use axum::http::Method;
    use serde_json::{Value, json};
    use tokio::join;

    use crate::passkey::Passkey;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::{come_in, new_person, sign_in};

    fn input(token: &str, handle: &str) -> Value {
        json!({"token": token, "handle": handle, "name": "  Ben \t Okafor "})
    }

    /// The start, and what the browser answers to it.
    async fn ready(s: &TestServer, token: &str, handle: &str) -> (Passkey, Value) {
        new_person(&s.nobody(), "invite", input(token, handle)).await
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let (mut hers, seq) = (olga.events().await, olga.call("client.boot", nothing()).await["seq"].as_i64().unwrap());
        let token = olga.invite(json!({"max_uses": 2})).await;

        let (key, mut made) = ready(&s, &token, " @Ben").await;
        made["name"] = json!("Firefox on Linux");
        let (account, _, ben) = s.nobody().sign_in("invite.finish", made).await;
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
            "channel_id": s.general, "last_read_id": 0, "notify": "default", "unread_count": 0, "mention_count": 0,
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
        let joined = ("member.joined".to_string(), json!({"channel": channel, "user_id": 2, "by_user_id": 2}));
        let read = ("read.updated".to_string(), json!({"membership": place}));
        let mut events = ben.events_since(seq).await.until(|e| e["type"] == "ping").await;
        events.truncate(events.len() - 2); // who is there, and the ping
        assert_eq!(told(&events), [created.clone(), joined.clone(), read]);
        assert_eq!(told(&hers.up_to_now().await), [created, joined]);
        assert_eq!(sign_in(&s.nobody(), &key).await.id, ben.id);
        assert_eq!(ben.call("passkey.list", nothing()).await["items"][0]["name"], "Firefox on Linux");

        // Who is signed in gets a second account, and this browser switches to it.
        let (_, eve) = come_in(&ben, "invite", input(&token, "eve")).await;
        assert_eq!(eve.call("client.boot", nothing()).await["me"]["user"]["handle"], "eve");
        // And the server knows where they are.
        let there = "SELECT json_group_array(json_array(account_id, workspace_id)) FROM memberships";
        assert_eq!(s.ask_server(there).await, json!([[1, 1], [2, 1], [3, 1]]));
    }

    #[tokio::test]
    async fn a_bot_keeps_its_handle() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        // Both somebody who begins now, and somebody who began before there was a bot.
        let (_, made) = ready(&s, &token, "stock").await;
        let bot = s.bot("stock").await;
        for deactivated in [false, true] {
            if deactivated {
                s.owner().call("user.deactivate", json!({"user": bot.id})).await;
            }
            let e = s.nobody().fails("invite.start", input(&token, "stock")).await;
            assert_eq!((e.status, e.message.as_str()), (409, "That handle is taken."));
            assert_eq!(e.field.as_deref(), Some("handle"));
        }
        assert_eq!(s.nobody().fails("invite.finish", made).await.message, "That handle is taken.");
        assert_eq!(s.owner().call("user.show", json!({"user": bot.id})).await["handle"], "stock");
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 1);
        // It costs no use, and in another workspace nobody knows that bot.
        let there = s.workspace("other").await;
        let elsewhere = there.owner().invite(nothing()).await;
        come_in(&there.nobody(), "invite", input(&elsewhere, "stock")).await;
        come_in(&s.nobody(), "invite", input(&token, "ben")).await;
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

        // A bad name for the passkey costs no attempt.
        let (_, mut made) = ready(&s, &token, "dora").await;
        for (name, message) in [("", "Enter a name."), (&"é".repeat(81), "Use at most 80 characters.")] {
            made["name"] = json!(name);
            let e = s.nobody().fails("invite.finish", made.clone()).await;
            assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, message, Some("name")));
        }
        made["name"] = json!("é".repeat(80));
        s.nobody().sign_in("invite.finish", made).await;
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

    #[tokio::test]
    async fn of_two_at_once_one_gets_the_handle() {
        let s = TestServer::start().await;
        let token = s.owner().invite(json!({"max_uses": 2})).await;
        let ((_, one), (_, two)) = (ready(&s, &token, "ben").await, ready(&s, &token, "Ben").await);
        let call = async |input: Value| {
            let nobody = s.nobody();
            let request = nobody.request(Method::POST, "/test/api/v1/invite.finish").json(&input);
            let res = nobody.raw(request).await;
            (res.status().as_u16(), res.json::<serde_json::Value>().await.unwrap()["error"]["field"].clone())
        };
        let (one, two) = join!(call(one), call(two));
        let mut got = [one, two];
        got.sort_unstable_by_key(|(status, _)| *status);
        assert_eq!(got, [(200, json!(null)), (409, json!("handle"))]);
        come_in(&s.nobody(), "invite", input(&token, "cara")).await;
    }
}

mod use_provider {
    use serde_json::json;

    use crate::provider::{server, through};
    use crate::server::nothing;

    #[tokio::test]
    async fn works() {
        let (s, small) = server().await;
        let token = s.owner().invite(json!({"max_uses": 1})).await;
        let input = json!({"token": token, "handle": " @Ben", "name": "  Ben \t Okafor "});
        // Until somebody comes back nobody is here, and nothing is used up.
        s.nobody().call("invite.use_provider", input.clone()).await;
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 1);
        let (to, ben) = through(&small, &s.nobody(), "invite.use_provider", input.clone(), "8").await;
        assert_eq!(to, "/test/c/general");
        let me = ben.call("client.boot", nothing()).await["me"]["user"].clone();
        assert_eq!((&me["handle"], &me["name"], &me["role"]), (&json!("ben"), &json!("Ben Okafor"), &json!("member")));
        assert_eq!(s.nobody().fails("invite.use_provider", input).await.status, 410);
    }

    #[tokio::test]
    async fn bad_input() {
        let (s, _) = server().await;
        let token = s.owner().invite(nothing()).await;
        for (field, value, status, message) in [
            ("token", "nothing", 404, "This invite link doesn’t work."),
            ("name", " ", 400, "Enter a name."),
            ("handle", "ben okafor", 400, "Use letters, numbers, dots, dashes and underscores."),
            ("handle", "olga", 409, "That handle is taken. If it is yours, sign in."),
        ] {
            let mut input = json!({"token": token, "handle": "ben", "name": "Ben"});
            input[field] = json!(value);
            let e = s.nobody().fails("invite.use_provider", input).await;
            assert_eq!((e.status, e.message.as_str()), (status, message), "{field}: {value}");
        }
    }
}

mod join {
    use axum::http::Method;
    use serde_json::json;
    use tokio::join;

    use super::DAY;
    use crate::ops::types;
    use crate::server::{Client, TestServer, nothing};

    async fn places(client: &Client) -> Vec<String> {
        let shown = client.call("account.show", nothing()).await;
        let all = shown["workspaces"].as_array().unwrap().iter();
        all.map(|one| one["address"].as_str().unwrap().to_string()).collect()
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let (olga, ben) = (s.owner(), other.member("ben").await);
        let (mut hers, seq) = (olga.events().await, olga.call("client.boot", nothing()).await["seq"].as_i64().unwrap());
        let token = s.link(&olga.invite(json!({"max_uses": 1})).await);
        let here = ben.at("test");

        let joined = ben.call("invite.join", token.clone()).await;
        let workspace = json!({
            "id": 1, "address": "test", "name": "Test", "role": "member", "unread": false, "mention_count": 0,
            "deleted_at": null, "gone_at": null, "deleted_by_handle": null,
        });
        assert_eq!(joined, workspace);
        // With the handle and the name of the account, and as a member in `general` only.
        let user = json!({
            "id": 2, "kind": "human", "handle": "ben", "name": "ben", "role": "member", "status": "",
            "avatar_url": null, "created_at": s.clock().now(), "deactivated_at": null,
        });
        let boot = here.call("client.boot", nothing()).await;
        assert_eq!((&boot["me"]["user"], boot["channels"].as_array().unwrap().len()), (&user, 1));
        assert_eq!(
            (&boot["channels"][0]["id"], &boot["channels"][0]["me"]["unread_count"]),
            (&json!(s.general), &json!(0))
        );
        assert_eq!(places(&ben).await, ["other", "test"]);

        let told = hers.up_to_now().await;
        assert_eq!(types(&told), ["user.created", "member.joined"]);
        assert_eq!((&told[0]["data"]["user"], &told[1]["data"]["user_id"]), (&user, &json!(2)));
        let own = here.events_since(seq).await.until(|e| e["type"] == "ping").await;
        assert_eq!(types(&own[..3]), ["user.created", "member.joined", "read.updated"]);

        // Again: nothing changes, also now that the invite is used up. It is the same account, and one user.
        let again = ben.call("invite.join", token.clone()).await;
        assert_eq!((&again["id"], &again["role"]), (&json!(1), &json!("member")));
        assert!(hers.up_to_now().await.is_empty());
        assert_eq!(olga.call("invite.join", token).await["role"], "owner");
        assert_eq!(s.ask("SELECT json_array((SELECT count(*) FROM users), uses) FROM invites").await, json!([2, 1]));
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 3);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let (olga, gus, bot) = (s.owner(), s.gone("gus").await, s.bot("bot").await);
        let token = s.link(&olga.invite(json!({"max_uses": 1})).await);
        let mut hers = olga.events().await;
        let out = "You were taken out of this workspace. Ask an admin to let you back in.";
        let nobody = "Sign in to go on.";
        for (client, status, code, message) in [
            (&gus, 403, "forbidden", out),
            // To the server a token is nobody.
            (&bot, 401, "unauthorized", nobody),
            (&olga.with_token().await, 401, "unauthorized", nobody),
            (&s.nobody(), 401, "unauthorized", nobody),
        ] {
            let e = client.fails("invite.join", token.clone()).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str(), e.field), (status, code, message, None));
        }
        assert!(hers.up_to_now().await.is_empty());
        assert_eq!(gus.fails("client.boot", nothing()).await.status, 404);
        assert_eq!(places(&gus).await, [""; 0]);
        assert_eq!(s.ask("SELECT json(uses) FROM invites").await, 0);

        // And one that has ended lets nobody in.
        let ben = s.outside("ben", false).await;
        let (used, old, cancelled) =
            (token, olga.invite(json!({"days": 1})).await, olga.invite(json!({"days": 1})).await);
        s.outside("cara", false).await.call("invite.join", used.clone()).await;
        olga.call("invite.revoke", json!({"invite_id": 3})).await;
        s.clock().advance(DAY);
        for (token, how) in
            [(used, "was already used"), (s.link(&old), "has expired"), (s.link(&cancelled), "was cancelled")]
        {
            let e = ben.fails("invite.join", token).await;
            assert_eq!((e.status, e.code.as_str(), e.message), (410, "gone", format!("This invite {how}.")));
        }
        assert_eq!(places(&ben).await, [""; 0]);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ben = s.outside("ben", false).await;
        let token = s.owner().invite(nothing()).await;
        for (client, wrong) in [(&ben, "nothing"), (&ben, &token[..42]), (&s.owner(), "nothing")] {
            let e = client.fails("invite.join", s.link(wrong)).await;
            assert_eq!((e.status, e.message.as_str()), (404, "This invite link doesn’t work."), "{wrong}");
        }
        for wrong in [nothing(), json!({"url": 1}), json!({"url": s.link(&token)["url"], "handle": "eve"})] {
            assert_eq!(ben.fails("invite.join", wrong).await.code, "invalid");
        }
        super::only_links_of_this_server(&ben, "invite.join", &s, &token).await;
    }

    /// Somebody new makes the account behind the link, and not on the page of the tokens. Any other link leads to no place but that page.
    #[tokio::test]
    async fn without_an_account_the_way_in_is_the_link() {
        let s = TestServer::start().await;
        // The address that the client for MCP asks.
        let (here, secret) = (s.addr.to_string(), s.owner().invite(nothing()).await);
        let link = |secret: &str| json!({"url": format!("http://{here}/test/invite#{secret}")});
        let (link, wrong, page) = (link(&secret), link("nothing"), json!(format!("http://{here}/account/tokens")));
        let nobody = s.nobody().with("host", &here);
        let dead = nobody.clone().with("authorization", "Bearer moot_server_not-a-real-token");
        let tools = crate::mcp::connect_to(&nobody, "/mcp").await;
        for (input, way) in [
            (link.clone(), &link["url"]),
            // Not a word on whether it works, or the workspace is there.
            (wrong.clone(), &wrong["url"]),
            (json!({"url": format!("https://chat.b.example/test/invite#{secret}")}), &page),
            (json!({"url": format!("javascript://{here}/test/invite#{secret}")}), &page),
            (json!({"url": secret}), &page),
            (nothing(), &page),
        ] {
            for client in [&nobody, &dead] {
                let res = client.raw(client.request(Method::POST, "/api/v1/invite.join").json(&input)).await;
                assert_eq!(res.status(), 401);
                assert_eq!(&res.json::<serde_json::Value>().await.unwrap()["error"]["open_url"], way, "{input}");
            }
            let call = rmcp::model::CallToolRequestParams::new("invite_join");
            let answer = tools.call_tool(call.with_arguments(input.as_object().cloned().unwrap())).await.unwrap();
            assert_eq!(&answer.structured_content.unwrap()["error"]["open_url"], way, "{input}");
        }
    }

    #[tokio::test]
    async fn of_two_at_once_one_gets_the_last_use() {
        let s = TestServer::start().await;
        let token = s.link(&s.owner().invite(json!({"max_uses": 1})).await);
        let (ben, cara) = (s.outside("ben", false).await, s.outside("cara", false).await);
        let call = async |client: &Client| {
            client.raw(client.request(Method::POST, "/api/v1/invite.join").json(&token)).await.status().as_u16()
        };
        // And who presses twice is in once.
        let (one, again, two) = join!(call(&ben), call(&ben), call(&cara));
        assert_eq!(one, again);
        assert_eq!((one.min(two), one.max(two)), (200, 410));
        assert_eq!(s.ask("SELECT json_array((SELECT count(*) FROM users), uses) FROM invites").await, json!([2, 1]));
    }
}
