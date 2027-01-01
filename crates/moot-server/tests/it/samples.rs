//! One valid input per operation, for a server that has been set up. The tests that go through the whole table use them.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use web_push_native::p256::{SecretKey, elliptic_curve::sec1::ToSec1Point};

/// The keys of a browser, and where its pushes go.
#[derive(Clone)]
pub struct Browser {
    pub secret: SecretKey,
    pub auth: [u8; 16],
    pub endpoint: String,
}

impl Browser {
    pub fn at(endpoint: &str) -> Self {
        Self { secret: SecretKey::from_slice(&[7; 32]).unwrap(), auth: [9; 16], endpoint: endpoint.into() }
    }

    pub fn p256dh(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.secret.public_key().to_sec1_point(false).as_bytes())
    }

    /// What `push.keep` takes.
    pub fn input(&self) -> Value {
        json!({"endpoint": self.endpoint, "p256dh": self.p256dh(), "auth": URL_SAFE_NO_PAD.encode(self.auth)})
    }
}

pub fn sample(id: &str) -> Value {
    match id {
        "server.info"
        | "server.check"
        | "server.list_problems"
        | "auth.logout"
        | "auth.list_sessions"
        | "account.show"
        | "server.list_actions"
        | "workspace.list_actions"
        | "account.list_tokens"
        | "workspace.list"
        | "client.boot"
        | "invite.list"
        | "auth.start"
        | "account.sign_in_link"
        | "passkey.start"
        | "passkey.list"
        | "push.key" => json!({}),
        // The tests share one log, in which nothing may be slow: see `numbers::listen`.
        "server.set_log" => json!({"log": "push=debug", "slow": "off", "for": "30m"}),
        "event.list" => json!({"since": 0}),
        "setup.start" => json!({
            "token": "nothing", "workspace_name": "Test", "workspace_address": "test", "handle": "olga", "name": "Olga",
        }),
        // No attempt is called so.
        "setup.finish" | "auth.finish" | "invite.finish" => json!({"attempt": "nothing", "credential": {}}),
        "auth.use_link" => json!({"token": "nothing"}),
        "passkey.create" | "provider.connect" | "push.subscribe" => json!({}),
        "auth.use_provider" | "provider.start" | "provider.again" => json!({"to": "/test/settings/account"}),
        "provider.disconnect" => json!({}),
        // No question has this one.
        "allow.show" => json!({"secret": "nothing"}),
        "allow.answer" => json!({"secret": "nothing", "allow": true}),
        "auth.demo" => json!({"handle": "mia"}),
        // Nobody has this one, and olga is the first account.
        "auth.revoke_session" => json!({"session_id": 999_999}),
        "account.update" => json!({"handle": "a-new-one"}),
        "account.list" => json!({"limit": 2}),
        "account.create_token" => json!({"name": "laptop"}),
        // Nobody has this one.
        "account.revoke_token" => json!({"token_id": 999_999}),
        "account.set_admin" => json!({"account": "olga", "server_admin": true}),
        "passkey.finish" => json!({"attempt": "nothing", "credential": {}, "name": "A test"}),
        "passkey.update" => json!({"passkey_id": 1, "name": "The old laptop"}),
        "passkey.delete" => json!({"passkey_id": 1}),
        "invite.start" | "invite.use_provider" => json!({"token": "nothing", "handle": "ben", "name": "Ben Okafor"}),
        "workspace.create" => json!({"name": "Dock", "address": "dock"}),
        "workspace.delete" | "workspace.restore" => json!({"address": "dock"}),
        // The name it has: nothing changes.
        "workspace.update" => json!({"name": "Test"}),
        "user.list" => json!({"limit": 2}),
        // Who is asked about is active, and the owner: the second one changes nothing, and the third is the wrong one.
        "user.show" | "user.reactivate" | "user.deactivate" => json!({"user": "@olga"}),
        "user.update" => json!({"status": "At the workshop"}),
        "user.set_role" => json!({"user": "@olga", "role": "owner"}),
        "user.create_bot" => json!({"handle": "stock-bot", "name": "Stock bot"}),
        "token.create" => json!({"name": "laptop"}),
        "token.list" => json!({}),
        // Nobody has this one.
        "token.revoke" => json!({"token_id": 999_999}),
        "channel.create" => json!({"name": "plans"}),
        "channel.list" => json!({"include_archived": true, "limit": 2}),
        // For `channel.archive` and `channel.leave` this is the wrong one: whoever wants to see them work makes another.
        "channel.show"
        | "channel.list_members"
        | "channel.archive"
        | "channel.unarchive"
        | "channel.join"
        | "channel.leave"
        | "channel.mark_read"
        | "typing.start" => json!({"channel": "#general"}),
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
        "message.search" => json!({"query": "hello", "limit": 2}),
        // The first one that is uploaded.
        "file.show" | "file.download" | "file.delete" => json!({"file_id": 1}),
        // `%PDF-1.7`
        "file.upload" => json!({"name": "plan.pdf", "content": "JVBERi0xLjc="}),
        "client.report" => json!({"kind": "crash", "page": "/c/:channel", "error": "TypeError", "version": "this"}),
        "presence.set" => json!({"state": "active"}),
        "push.keep" => Browser::at("https://fcm.googleapis.com/fcm/send/test").input(),
        "push.unsubscribe" => json!({"endpoint": "https://fcm.googleapis.com/fcm/send/test"}),
        "invite.create" => json!({"days": 1, "max_uses": 1}),
        // The first one that is made.
        "invite.revoke" => json!({"invite_id": 1}),
        // Of no server: whoever wants the answer of this one has `Workspace::link`.
        "invite.show" | "invite.join" => json!({"url": "http://127.0.0.1:1/test/invite#nothing"}),
        "webhook.create" => json!({"kind": "incoming", "name": "Deploys", "channel": "#general"}),
        "webhook.list" => json!({}),
        // The first one that is made.
        "webhook.delete" => json!({"webhook_id": 1}),
        _ => panic!("samples.rs has no input for {id}: add one"),
    }
}
