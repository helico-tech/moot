//! Who may call what: every operation, called by every kind of caller.

use moot_api::{OPS, Who};

use crate::samples::sample;
use crate::server::TestServer;

/// Who may call an operation: testing.md, section 9.1.
#[derive(Debug, PartialEq)]
enum Rule {
    Anyone,
}

/// One line per operation. An id without one fails the test, so nobody forgets to say who may call a new operation.
fn rule(id: &str) -> Rule {
    match id {
        "server.info" => Rule::Anyone,
        _ => panic!("access.rs has no rule for {id}: add its line, from contract.md, section 9"),
    }
}

#[tokio::test]
async fn every_operation_lets_in_who_may_call_it() {
    let s = TestServer::start().await;
    let callers = [
        ("nobody", s.nobody()),
        ("member", s.member("ada").await),
        ("bot", s.bot("bot").await),
        ("admin", s.admin("ben").await),
        ("owner", s.owner()),
    ];
    for op in OPS {
        let rule = rule(op.id);
        assert_eq!(rule == Rule::Anyone, op.who == Who::Anyone, "{}: the table says {:?}", op.id, op.who);
        for (name, caller) in &callers {
            println!("{} as {name}", op.id); // shown when the call below fails
            match rule {
                Rule::Anyone => caller.call(op.id, sample(op.id)).await,
            };
        }
    }
}
