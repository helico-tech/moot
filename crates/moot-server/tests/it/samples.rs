//! One valid input per operation, for a server that has been set up. The tests that go through the whole table use them.

use serde_json::{Value, json};

pub fn sample(id: &str) -> Value {
    match id {
        "server.info" | "auth.logout" | "client.boot" => json!({}),
        "setup.complete" => json!({
            "token": "nothing", "workspace_name": "Test", "handle": "olga", "name": "Olga", "password": "ten or more",
        }),
        "auth.login" => json!({"handle": "olga", "password": "ten or more"}),
        _ => panic!("samples.rs has no input for {id}: add one"),
    }
}
