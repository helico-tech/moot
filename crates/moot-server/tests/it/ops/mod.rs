//! What each operation does: a file per noun, in it a module per verb, with the functions of testing.md, section 2.3.

mod account;
mod allow;
mod auth;
mod channel;
mod client;
mod dm;
mod event;
mod file;
mod invite;
mod message;
mod passkey;
mod presence;
mod provider;
pub mod push;
mod server;
mod setup;
mod token;
mod typing;
mod user;
mod webhook;
mod workspace;

use serde_json::{Value, json};

use crate::access::NO_WORKSPACE;
use crate::server::{ApiError, TestServer};

/// The type of each event.
pub fn types(events: &[Value]) -> Vec<&str> {
    events.iter().map(|e| e["type"].as_str().unwrap()).collect()
}

pub fn is(e: ApiError, status: u16, message: &str) {
    assert_eq!((e.status, e.message.as_str(), e.field), (status, message, None));
}

/// The token is not for this, whoever has it: contract.md, section 1, "What a token may do".
pub fn needs_another_key(e: ApiError) {
    assert_eq!((e.status, e.code.as_str(), e.field), (403, "forbidden", None));
    assert!(e.message.starts_with("This token may not do that. "), "{}", e.message);
}

/// Of a row that a person has to say yes to, and that has no other field.
pub async fn no_such_question(id: &str) {
    let (s, _) = crate::provider::server().await;
    let e = s.owner().fails(id, json!({"question": "nothing"})).await;
    assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (410, "gone", Some("question")));
}

/// Nobody, and somebody who was deactivated.
pub async fn refused_without_a_session(id: &str, input: Value) {
    let s = TestServer::start().await;
    let e = s.nobody().fails(id, input.clone()).await;
    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (401, "unauthorized", "Sign in to go on."));
    let e = s.gone("gus").await.fails(id, input).await;
    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "not_found", NO_WORKSPACE));
}

/// A private channel is not there for those who are not in it, the owner too: the same answer as for one that never was. The
/// input gets the channel.
pub async fn hidden_from_outsiders(id: &str, mut input: Value) {
    let s = TestServer::start().await;
    let ben = s.member("ben").await;
    let secret = s.private("secret", &[ben.id]).await;
    let mut events = ben.events().await;
    for client in [s.member("ada").await, s.bot("bot").await, s.admin("cleo").await, s.owner()] {
        input["channel"] = json!(999);
        let none = client.fails(id, input.clone()).await;
        assert_eq!((none.status, none.code.as_str()), (404, "not_found"));
        for channel in [json!(secret), json!(secret.to_string()), json!("secret"), json!("#secret")] {
            input["channel"] = channel;
            assert_eq!(client.fails(id, input.clone()).await, none, "{input}");
        }
    }
    assert!(events.up_to_now().await.is_empty());
}

/// Ids and names that lead nowhere, and what is no channel at all. The input gets the channel.
pub async fn no_such_channel(id: &str, mut input: Value) {
    let s = TestServer::start().await;
    let olga = s.owner();
    for channel in
        [json!(0), json!(999), json!("999"), json!(""), json!("#"), json!("##general"), json!("gener"), json!("%")]
    {
        input["channel"] = channel;
        let e = olga.fails(id, input.clone()).await;
        assert_eq!(e.code, "not_found", "{input}");
        is(e, 404, "This conversation doesn’t exist, or you’re not in it.");
    }
    for channel in [json!(null), json!([1]), json!({"id": 1}), json!(1.5)] {
        input["channel"] = channel;
        let e = olga.fails(id, input.clone()).await;
        assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some("channel")), "{input}");
    }
    input["channel"] = json!("general");
    input["no_such_field"] = json!(1);
    let e = olga.fails(id, input).await;
    assert_eq!((e.status, e.field.as_deref()), (400, Some("no_such_field")));
}
