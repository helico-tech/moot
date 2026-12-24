//! One valid input per operation, for a server that has been set up. The tests that go through the whole table use them.

use serde_json::{Value, json};

pub fn sample(id: &str) -> Value {
    match id {
        "server.info" => json!({}),
        _ => panic!("samples.rs has no input for {id}: add one"),
    }
}
