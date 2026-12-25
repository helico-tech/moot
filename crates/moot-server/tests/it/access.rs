//! Who may call what: every operation, called by every kind of caller.

use moot_api::{OPS, Who};
use moot_server::store::newest_seq;

use crate::samples::sample;
use crate::server::TestServer;

/// Who may call an operation: testing.md, section 9.1.
#[derive(Debug, PartialEq)]
enum Rule {
    Anyone,
    /// Everyone, and all are told the same: it asks for a secret that the sample has not got. Section 9.5 has the right one.
    AnyoneWith(&'static str),
    SignedIn,
    /// Who is signed in with a browser. A token gets nowhere, and so a bot does not either.
    WithASession,
}

/// One line per operation. An id without one fails the test, so nobody forgets to say who may call a new operation.
fn rule(id: &str) -> Rule {
    match id {
        "server.info" => Rule::Anyone,
        "setup.complete" => Rule::AnyoneWith("moot is already set up."),
        "auth.login" => Rule::AnyoneWith("That handle and password don’t match."),
        "auth.logout" => Rule::WithASession,
        "client.boot" => Rule::SignedIn,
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
    for op in OPS {
        let rule = rule(op.id);
        let anyone = matches!(rule, Rule::Anyone | Rule::AnyoneWith(_));
        assert_eq!(anyone, op.who == Who::Anyone, "{}: the table says {:?}", op.id, op.who);
        for (name, caller) in &callers {
            println!("{} as {name}", op.id); // shown when the call below fails
            let signed_in = !["nobody", "gone"].contains(name);
            match rule {
                Rule::AnyoneWith(refusal) => assert_eq!(caller.fails(op.id, sample(op.id)).await.message, refusal),
                Rule::SignedIn | Rule::WithASession if !signed_in => {
                    let e = caller.fails(op.id, sample(op.id)).await;
                    assert_eq!(
                        (e.status, e.code.as_str(), e.message.as_str()),
                        (401, "unauthorized", "Sign in to go on.")
                    );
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
                Rule::Anyone | Rule::SignedIn => drop(caller.call(op.id, sample(op.id)).await),
            }
        }
    }
    assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "something was changed");
}
