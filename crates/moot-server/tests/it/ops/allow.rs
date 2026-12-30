//! The two steps of the page `/account/allow`, one at a time. What must not happen there is in `signing_in.rs`, `questions`.

use serde_json::{Value, json};

use crate::server::Client;
use crate::signing_in::secret_of;

/// What the page takes for the link of this answer.
fn page(asked: &Value) -> Value {
    json!({"secret": secret_of(asked)})
}

async fn shows(client: &Client, asked: &Value) -> Value {
    client.call("allow.show", page(asked)).await
}

mod show {
    use moot_api::May;

    use super::*;
    use crate::ops::is;
    use crate::provider::{new_person, server};
    use crate::server::{TestServer, nothing};
    use crate::signing_in::another;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let program = ada.with_token_that(May::Manage).await.with("x-forwarded-for", "203.0.113.9");
        let now = s.clock().now().0;
        let input = json!({"name": "laptop", "may": "write"});
        let asked = program.needs_a_yes("token.create", input.clone()).await;
        let mut shown = shows(&ada, &asked).await;
        let id = s.ask("SELECT json(max(id)) FROM tokens").await;
        let expected = json!({
            "operation": "token.create", "action": "Create an access token", "workspace_name": "Test", "workspace_address": "test",
            "lines": ["“laptop”, for @ada, may write"],
            "asked_with": {"token_id": id, "name": "a test", "created_at": now, "workspace_address": "test"},
            "asked_how": "http", "asked_from": "203.0.113.9", "asked_at": now, "expires_at": now + 600_000,
            "prove": null, "needs_passkey": true, "start": null, "outcome": null, "message": null,
        });
        assert_eq!(shown, expected, "she came in with a link, and has nothing to show");
        assert_eq!(asked["about"]["input"], json!({"name": "laptop", "may": "write", "user": ada.id}));

        // With a passkey: a new attempt each time.
        let (_, _, ada) = another(&ada, "Mine").await;
        shown = shows(&ada, &asked).await;
        assert_eq!((&shown["prove"], &shown["needs_passkey"]), (&json!("passkey"), &json!(false)));
        assert_ne!(shown["start"]["attempt"], shows(&ada, &asked).await["start"]["attempt"]);

        // How it was asked: by a terminal, by an agent, and in a browser.
        let cli = program.clone().with("user-agent", "moot/0.7.0");
        assert_eq!(shows(&ada, &cli.needs_a_yes("token.create", input).await).await["asked_how"], "cli");
        let shown = shows(&ada, &ada.needs_a_yes("passkey.create", nothing()).await).await;
        assert_eq!((&shown["asked_how"], &shown["asked_with"]), (&json!("web"), &json!(null)));
    }

    /// What Allow will ask for.
    #[tokio::test]
    async fn what_to_show() {
        let (s, small) = server().await;
        let cara = new_person(&s, &small, "cara", "7").await;
        let link = asks(&cara).await;
        let shown = shows(&cara, &link).await;
        assert_eq!(
            (&shown["prove"], &shown["start"], &shown["needs_passkey"]),
            (&json!("provider"), &json!(null), &json!(false))
        );
        // The first passkey of somebody can only be made without one, and notifications are no power over anything.
        let ada = s.member("ada").await;
        for (id, prove) in
            [("passkey.create", json!(null)), ("push.subscribe", json!(null)), ("provider.connect", json!(null))]
        {
            let shown = shows(&ada, &ada.needs_a_yes(id, nothing()).await).await;
            assert_eq!((&shown["prove"], &shown["needs_passkey"]), (&prove, &json!(false)), "{id}");
        }
        let (_, _, ada) = another(&ada.with_session().await, "Mine").await;
        for (id, prove) in [
            ("passkey.create", json!("passkey")),
            ("push.subscribe", json!(null)),
            ("provider.connect", json!("passkey")),
        ] {
            assert_eq!(shows(&ada, &ada.needs_a_yes(id, nothing()).await).await["prove"], prove, "{id}");
        }
    }

    async fn asks(client: &Client) -> Value {
        client.needs_a_yes("passkey.create", nothing()).await
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let program = ada.with_token_that(May::Manage).await;
        let asked = program.needs_a_yes("invite.create", nothing()).await;
        for client in [s.nobody(), program.clone(), s.bot("bot").await] {
            is(client.fails("allow.show", page(&asked)).await, 401, "Sign in to go on.");
        }
        // Somebody else, and the server admin too.
        for client in [s.member("ben").await, s.owner()] {
            let e = client.fails("allow.show", page(&asked)).await;
            assert_eq!(e.code, "gone");
            is(e, 410, "This question is over. Ask again from where you came.");
        }
        // The other secret is not for the page.
        let e = ada.fails("allow.show", json!({"secret": asked["question"]})).await;
        assert_eq!(e.status, 410);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let e = s.owner().fails("allow.show", nothing()).await;
        assert_eq!((e.status, e.field.as_deref()), (400, Some("secret")));
        assert_eq!(s.owner().fails("allow.show", json!({"secret": "x".repeat(100_000)})).await.status, 410);
    }
}

mod answer {
    use moot_api::May;

    use super::*;
    use crate::ops::is;
    use crate::passkey::Passkey;
    use crate::provider::{new_person, server, through, with_a_passkey};
    use crate::samples::Browser;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::{another, origin, says_no, says_yes};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (key, _, ada) = another(&s.member("ada").await, "Mine").await;
        let program = ada.with_token_that(May::Manage).await;
        let input = json!({"days": 2, "max_uses": 3});
        let again = |asked: &Value| {
            let mut input = input.clone();
            input["question"] = asked["question"].clone();
            input
        };
        let asked = program.needs_a_yes("invite.create", input.clone()).await;
        assert_eq!(program.needs_a_yes("invite.create", again(&asked)).await, asked, "nobody answered yet");
        let (answer, old) = (says_yes(&ada, &key, &asked).await, &ada);
        assert_eq!(answer.0, json!({"outcome": "done", "message": null}));
        let made = program.call("invite.create", again(&asked)).await;
        assert_eq!((&made["invite"]["max_uses"], &made["invite"]["created_by"]), (&json!(3), &json!(ada.id)));
        // The passkey made the session fresh, with a new secret.
        let ada = answer.1;
        assert_eq!(old.fails("account.show", nothing()).await.status, 401);
        let shown = shows(&ada, &asked).await;
        assert_eq!((&shown["outcome"], &shown["start"]), (&json!("done"), &json!(null)));
        assert!(!shown.to_string().contains("invite#"), "what is secret is for who asked");

        let asked = program.needs_a_yes("invite.create", input.clone()).await;
        assert_eq!(says_no(&ada, &asked).await, json!({"outcome": "no", "message": null}));
        let e = program.fails("invite.create", again(&asked)).await;
        assert_eq!(e.code, "forbidden");
        is(e, 403, "Somebody said no to this in the browser.");
        assert_eq!(shows(&ada, &asked).await["outcome"], "no");
        assert_eq!(s.ask("SELECT json(count(*)) FROM invites").await, 1);
        let list = s.owner().call("workspace.list_actions", nothing()).await;
        assert_eq!(list["count"], 1);
        let action = &list["items"][0];
        assert_eq!(action["key"], "session");
        assert_eq!(action["by_id"], ada.id);
        assert_eq!(action["asked_by_token_id"], 1);
        assert!(action["token_id"].is_null());
        assert!(action["sentence"].as_str().unwrap().contains("Allow for the token “a test”"));
    }

    /// `passkey.create`: the button makes it, on the page.
    #[tokio::test]
    async fn a_passkey_is_made_on_the_page() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let input = json!({"name": "Laptop"});
        let asked = ada.needs_a_yes("passkey.create", input.clone()).await;
        shows(&ada, &asked).await;
        let yes = json!({"secret": secret_of(&asked), "allow": true});
        let make = async |client: &Client| {
            let start = client.call("passkey.start", nothing()).await;
            let (_, made) = Passkey::make(&start, &origin(client));
            json!({"attempt": start["attempt"], "credential": made, "name": "Chrome on Mac", "secret": secret_of(&asked)})
        };
        // Not before she pressed.
        is(
            ada.fails("passkey.finish", make(&ada).await).await,
            410,
            "This question is over. Ask again from where you came.",
        );
        // Even a first passkey, with no assertion to show yet, requires this session to have seen the page.
        let other = ada.with_session().await;
        assert_eq!(other.fails("allow.answer", yes.clone()).await.status, 409);
        shows(&other, &asked).await;
        // Both have seen it. The first preview still works, but the second session cannot take over.
        assert_eq!(ada.call("allow.answer", yes.clone()).await["outcome"], "go");
        assert_eq!(other.fails("allow.answer", yes).await.status, 410);
        assert_eq!(other.fails("allow.show", page(&asked)).await.status, 410);
        assert_eq!(shows(&ada, &asked).await["outcome"], "go", "the page was loaded again");
        // Only in the session that pressed.
        assert_eq!(other.fails("passkey.finish", make(&other).await).await.status, 410);
        let (made, _, new) = ada.sign_in("passkey.finish", make(&ada).await).await;
        assert_eq!(made["name"], "Laptop", "the name that was asked for");
        let again = json!({"name": "Laptop", "question": asked["question"]});
        assert_eq!(new.call("passkey.create", again).await, made);
        assert_eq!(shows(&new, &asked).await["outcome"], "done");
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM passkeys").await, 1);
    }

    #[tokio::test]
    async fn only_the_claiming_session_can_cancel_its_browser_step() {
        let s = TestServer::start().await;
        let (key, _, ada) = another(&s.member("ada").await, "Mine").await;
        let other = ada.with_session().await;
        let program = ada.with_server_token(May::Manage).await;
        let asked = program.needs_a_yes("passkey.create", nothing()).await;
        let competing = crate::signing_in::yes(&other, &key, &asked).await;
        let (told, winner) = says_yes(&ada, &key, &asked).await;
        assert_eq!(told["outcome"], "go");
        assert_eq!(other.fails("allow.answer", competing).await.status, 410);
        let no = json!({"secret": secret_of(&asked), "allow": false});
        assert_eq!(other.fails("allow.answer", no.clone()).await.status, 410);
        assert_eq!(shows(&winner, &asked).await["outcome"], "go");
        assert_eq!(winner.call("allow.answer", no).await["outcome"], "no");
        assert_eq!(shows(&winner, &asked).await["outcome"], "no");
        assert_eq!(program.fails("passkey.create", json!({"question": asked["question"]})).await.status, 403);
    }

    /// `provider.connect`: the button leads to the provider, and coming back answers it.
    #[tokio::test]
    async fn an_account_is_connected_from_the_page() {
        let (s, small) = server().await;
        let (key, _, ben) = another(&with_a_passkey(&s, "ben").await, "Mine").await;
        let asked = ben.needs_a_yes("provider.connect", nothing()).await;
        let (told, ben) = says_yes(&ben, &key, &asked).await;
        assert_eq!(told["outcome"], "go");
        let input = json!({"to": "/account/allow", "secret": secret_of(&asked)});
        let (to, ben) = through(&small, &ben, "provider.start", input, "9").await;
        assert_eq!(to, "/account/allow");
        assert_eq!(ben.call("provider.connect", json!({"question": asked["question"]})).await, json!({}));
        assert_eq!(shows(&ben, &asked).await["outcome"], "done");
        assert_eq!(ben.call("account.show", nothing()).await["connected"], true);
    }

    /// `push.subscribe`, also for a token: the browser that pressed gets the notifications.
    #[tokio::test]
    async fn notifications_go_on_in_the_browser_that_pressed() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let program = ada.with_token_that(May::Manage).await;
        let asked = program.needs_a_yes("push.subscribe", nothing()).await;
        let mut input = Browser::at("https://fcm.googleapis.com/fcm/send/ada").input();
        input["secret"] = json!(secret_of(&asked));
        shows(&ada, &asked).await;
        // For the workspace that asked, and no other.
        let other = s.workspace("other").await;
        other.member("ada").await;
        assert_eq!(ada.at("other").fails("push.keep", input.clone()).await.status, 410);
        ada.call("allow.answer", json!({"secret": secret_of(&asked), "allow": true})).await;
        assert_eq!(ada.at("other").fails("push.keep", input.clone()).await.status, 410);
        assert_eq!(other.ask("SELECT json(count(*)) FROM push_subscriptions").await, 0);
        ada.call("push.keep", input).await;
        assert_eq!(program.call("push.subscribe", json!({"question": asked["question"]})).await, json!({}));
        assert_eq!(s.ask("SELECT json(count(*)) FROM push_subscriptions").await, 1);
    }

    /// Who is connected with the login provider and has no passkey shows it is them there, for this question.
    #[tokio::test]
    async fn at_the_login_provider() {
        let (s, small) = server().await;
        let mut cara = new_person(&s, &small, "cara", "7").await;
        cara.id = s.ask("SELECT json(id) FROM users WHERE handle = 'cara'").await.as_i64().unwrap();
        cara.account = s.ask_server("SELECT json(id) FROM accounts WHERE handle = 'cara'").await.as_i64().unwrap();
        let program = cara.with_token_that(May::Manage).await;
        let asked = program.needs_a_yes("invite.create", nothing()).await;
        let other = program.needs_a_yes("invite.create", nothing()).await;
        let yes = |asked: &Value| json!({"secret": secret_of(asked), "allow": true});
        // She came in a moment ago, and that is not enough here.
        shows(&cara, &asked).await;
        let e = cara.fails("allow.answer", yes(&asked)).await;
        assert_eq!((e.code.as_str(), e.prove.as_deref()), ("needs_person", Some("provider")));
        let input = json!({"to": "/account/allow", "secret": secret_of(&asked)});
        let (to, cara) = through(&small, &cara, "provider.again", input, "7").await;
        assert_eq!(to, "/account/allow");
        shows(&cara, &other).await;
        assert_eq!(
            cara.fails("allow.answer", yes(&other)).await.prove.as_deref(),
            Some("provider"),
            "it was for the first one"
        );
        assert_eq!(shows(&cara, &asked).await["prove"], json!(null));
        assert_eq!(cara.call("allow.answer", yes(&asked)).await["outcome"], "done");
        assert_eq!(s.ask("SELECT json(count(*)) FROM invites WHERE created_by > 1").await, 1);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let program = ada.with_token_that(May::Manage).await;
        let asked = program.needs_a_yes("invite.create", nothing()).await;
        let bot = s.bot("bot").await;
        for allow in [true, false] {
            let input = json!({"secret": secret_of(&asked), "allow": allow});
            // Also the very token that asked.
            for client in [&s.nobody(), &program, &bot] {
                is(client.fails("allow.answer", input.clone()).await, 401, "Sign in to go on.");
            }
            is(
                s.owner().fails("allow.answer", input).await,
                410,
                "This question is over. Ask again from where you came.",
            );
        }
        // Who has nothing to show makes a passkey first. Saying no needs nothing.
        shows(&ada, &asked).await;
        let input = |allow: bool| json!({"secret": secret_of(&asked), "allow": allow});
        let e = ada.fails("allow.answer", input(true)).await;
        assert_eq!((e.code.as_str(), e.message.as_str()), ("conflict", "Make a passkey first."));
        assert_eq!(ada.call("allow.answer", input(false)).await["outcome"], "no");
        assert_eq!(s.ask("SELECT json(count(*)) FROM invites").await, 0);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (input, field) in [(json!({"allow": true}), "secret"), (json!({"secret": "x"}), "allow")] {
            assert_eq!(ada.fails("allow.answer", input).await.field.as_deref(), Some(field));
        }
        let (_, _, ada) = another(&ada, "Mine").await;
        let asked = ada.with_token_that(May::Manage).await.needs_a_yes("invite.create", nothing()).await;
        let shown = shows(&ada, &asked).await;
        let input =
            json!({"secret": secret_of(&asked), "allow": true, "attempt": shown["start"]["attempt"], "credential": {}});
        assert_eq!(ada.fails("allow.answer", input).await.status, 400);
        assert_eq!(shows(&ada, &asked).await["outcome"], json!(null), "it is still open");
    }
}
