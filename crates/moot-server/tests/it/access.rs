//! Who may call what: every operation, called by every kind of caller.

use moot_api::{OPS, Who};
use moot_server::store::newest_seq;
use serde_json::json;

use crate::samples::sample;
use crate::server::{Client, TestServer};

/// Who may call an operation: testing.md, section 9.1.
#[derive(Debug, PartialEq)]
enum Rule {
    Anyone,
    /// Everyone, and all are told the same: it asks for a secret that the sample has not got. Section 9.5 has the right one.
    AnyoneWith(&'static str),
    SignedIn,
    Admin,
    /// In a public channel everyone who is signed in. In a private one those who are in it, and no admin more.
    CanRead,
    /// Who is signed in with a browser. A token gets nowhere, and so a bot does not either.
    WithASession,
    /// Everyone who is signed in, about what they made themselves. An admin about everybody's.
    Own,
}

/// One line per operation. An id without one fails the test, so nobody forgets to say who may call a new operation.
fn rule(id: &str) -> Rule {
    match id {
        "server.info" => Rule::Anyone,
        "setup.complete" => Rule::AnyoneWith("moot is already set up."),
        "auth.login" => Rule::AnyoneWith("That handle and password don’t match."),
        "auth.logout" | "invite.create" => Rule::WithASession,
        "client.boot" | "user.list" | "user.show" => Rule::SignedIn,
        "workspace.update" => Rule::Admin,
        "channel.members" => Rule::CanRead,
        "invite.list" | "invite.revoke" => Rule::Own,
        "invite.show" | "invite.accept" => Rule::AnyoneWith("This invite link doesn’t work."),
        _ => panic!("access.rs has no rule for {id}: add its line, from contract.md, section 9"),
    }
}

#[tokio::test]
async fn every_operation_lets_in_who_may_call_it() {
    let s = TestServer::start().await;
    let callers = [
        ("nobody", s.nobody()),
        ("gone", s.gone("gus").await),
        ("member", s.member("ada").await),
        ("bot", s.bot("bot").await),
        ("admin", s.admin("ben").await),
        ("owner", s.owner()),
    ];
    let inside = ["member", "bot"];
    let ids: Vec<_> = callers.iter().filter(|(name, _)| inside.contains(name)).map(|(_, caller)| caller.id).collect();
    let secret = s.private("secret", &ids).await;
    let other = s.member("cara").await;
    for op in OPS {
        let rule = rule(op.id);
        let anyone = matches!(rule, Rule::Anyone | Rule::AnyoneWith(_));
        assert_eq!(anyone, op.who == Who::Anyone, "{}: the table says {:?}", op.id, op.who);
        for (name, caller) in &callers {
            println!("{} as {name}", op.id); // shown when the call below fails
            let signed_in = !["nobody", "gone"].contains(name);
            // The sample is about a public channel.
            let about = |channel: i64| {
                let mut input = sample(op.id);
                input["channel"] = json!(channel);
                input
            };
            match rule {
                Rule::AnyoneWith(refusal) => assert_eq!(caller.fails(op.id, sample(op.id)).await.message, refusal),
                Rule::SignedIn | Rule::Admin | Rule::CanRead | Rule::WithASession | Rule::Own if !signed_in => {
                    let e = caller.fails(op.id, sample(op.id)).await;
                    assert_eq!(
                        (e.status, e.code.as_str(), e.message.as_str()),
                        (401, "unauthorized", "Sign in to go on.")
                    );
                }
                Rule::Admin if !["admin", "owner"].contains(name) => {
                    let e = caller.fails(op.id, sample(op.id)).await;
                    let admins = "Only an admin can do this.";
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", admins));
                }
                Rule::CanRead => {
                    caller.call(op.id, sample(op.id)).await;
                    if inside.contains(name) {
                        caller.call(op.id, about(secret)).await;
                    } else {
                        let (hidden, none) = (caller.fails(op.id, about(secret)), caller.fails(op.id, about(999)));
                        let (hidden, none) = (hidden.await, none.await);
                        assert_eq!((hidden.status, hidden.code.as_str()), (404, "not_found"));
                        assert_eq!(hidden, none, "it says that the channel exists");
                    }
                }
                Rule::WithASession => {
                    let e = caller.with_token().await.fails(op.id, sample(op.id)).await;
                    let browser = "Sign in with a browser to do this.";
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", browser));
                    if *name != "bot" {
                        // In one of its own: what this does may end the session.
                        caller.with_session().await.call(op.id, sample(op.id)).await;
                    }
                }
                Rule::Own => {
                    let admin = ["admin", "owner"].contains(name);
                    let theirs = made(&other).await;
                    // A bot makes none.
                    let own = if *name == "bot" { None } else { Some(made(caller).await) };
                    if op.id == "invite.list" {
                        let list = caller.call(op.id, sample(op.id)).await;
                        let ids: Vec<_> = list["items"].as_array().unwrap().iter().map(|i| i["id"].as_i64()).collect();
                        assert_eq!((ids.contains(&own), ids.contains(&Some(theirs))), (own.is_some(), admin), "{list}");
                        continue;
                    }
                    if let Some(own) = own {
                        caller.call(op.id, json!({"invite_id": own})).await;
                    }
                    if admin {
                        caller.call(op.id, json!({"invite_id": theirs})).await;
                    } else {
                        let hidden = caller.fails(op.id, json!({"invite_id": theirs})).await;
                        assert_eq!((hidden.status, hidden.code.as_str()), (404, "not_found"));
                        assert_eq!(
                            hidden,
                            caller.fails(op.id, json!({"invite_id": 999})).await,
                            "it says that it exists"
                        );
                    }
                }
                Rule::Anyone | Rule::SignedIn | Rule::Admin => drop(caller.call(op.id, sample(op.id)).await),
            }
        }
    }
    assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "something was changed");
}

/// The id of a new invite by this person.
async fn made(by: &Client) -> i64 {
    by.with_session().await.call("invite.create", json!({})).await["invite"]["id"].as_i64().unwrap()
}
