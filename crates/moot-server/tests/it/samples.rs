//! One valid input per operation, for a server that has been set up. The tests that go through the whole table use them.

use serde_json::{Value, json};

pub fn sample(id: &str) -> Value {
    match id {
        "server.info"
        | "auth.logout"
        | "account.show"
        | "client.boot"
        | "invite.list"
        | "auth.start"
        | "account.sign_in_link"
        | "passkey.start"
        | "passkey.list" => json!({}),
        "setup.start" => json!({
            "token": "nothing", "workspace_name": "Test", "workspace_address": "test", "handle": "olga", "name": "Olga",
        }),
        // No attempt is called so.
        "setup.finish" | "auth.finish" | "invite.finish" => json!({"attempt": "nothing", "credential": {}}),
        "auth.use_link" => json!({"token": "nothing"}),
        "auth.demo" => json!({"handle": "mia"}),
        "passkey.finish" => json!({"attempt": "nothing", "credential": {}, "name": "A test"}),
        "passkey.rename" => json!({"passkey_id": 1, "name": "The old laptop"}),
        "passkey.remove" => json!({"passkey_id": 1}),
        "invite.start" => json!({"token": "nothing", "handle": "ben", "name": "Ben Okafor"}),
        "setup.complete" => json!({
            "token": "nothing", "workspace_name": "Test", "workspace_address": "test", "handle": "olga", "name": "Olga", "password": "ten or more",
        }),
        "auth.login" => json!({"handle": "olga", "password": "ten or more"}),
        "workspace.create" => json!({"name": "Dock", "address": "dock"}),
        // The name it has: nothing changes.
        "workspace.update" => json!({"name": "Test"}),
        "user.list" => json!({"limit": 2}),
        "user.show" => json!({"user": "@olga"}),
        "channel.create" => json!({"name": "plans"}),
        "channel.list" => json!({"archived": true, "limit": 2}),
        // For `channel.archive` and `channel.leave` this is the wrong one: whoever wants to see them work makes another.
        "channel.show" | "channel.members" | "channel.archive" | "channel.unarchive" | "channel.join"
        | "channel.leave" | "channel.mark_read" => json!({"channel": "#general"}),
        // For `channel.remove_member` it is the wrong one too.
        "channel.add_member" | "channel.remove_member" => json!({"channel": "#general", "user": "@olga"}),
        "channel.update" => json!({"channel": "#general", "topic": "News"}),
        "channel.set_notify" => json!({"channel": "#general", "notify": "none"}),
        "dm.open" => json!({"users": ["@olga"]}),
        "message.send" => json!({"channel": "#general", "text": "Hello"}),
        "message.list" => json!({"channel": "#general", "limit": 2}),
        // The first one that is sent.
        "message.show" | "message.delete" => json!({"message_id": 1}),
        "message.edit" => json!({"message_id": 1, "text": "Hello again"}),
        "message.react" | "message.unreact" => json!({"message_id": 1, "emoji": "🎉"}),
        "invite.create" => json!({"days": 1, "max_uses": 1}),
        // The first one that is made.
        "invite.revoke" => json!({"invite_id": 1}),
        "invite.show" => json!({"token": "nothing"}),
        "invite.accept" => json!({
            "token": "nothing", "handle": "ben", "name": "Ben Okafor", "password": "ten or more",
        }),
        _ => panic!("samples.rs has no input for {id}: add one"),
    }
}
