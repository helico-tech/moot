use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Channel, Membership, Message, Notify, ThreadState, Time, User, Workspace};

/// One frame of `GET /api/v1/events`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    /// The place to resume from. Not on `typing`, `presence` and `reset`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    pub at: Time,
    #[serde(flatten)]
    pub body: EventBody,
}

/// An event of a type that is not in this document: pass over it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OtherEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    pub r#type: String,
    pub at: Time,
    pub data: Map<String, Value>,
}

// For the document only. Not `///`: it would stand there.
#[derive(JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
#[expect(dead_code, reason = "nothing goes through it")]
enum AnyEvent {
    Event(Box<Event>),
    Other(OtherEvent),
}

/// Some of the stored events, oldest first.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct EventPage {
    // So it never goes through `Event`.
    /// Each as it was stored. One from before an upgrade can lack a field that came later.
    #[schemars(with = "Vec<AnyEvent>")]
    pub items: Vec<Value>,
    pub count: u32,
    pub limit: u32,
    /// Whether there are more after `seq`.
    pub truncated: bool,
    /// The next `since`. It moves on, also when nothing was for you.
    pub seq: i64,
    /// What came after `since` is not all there any more: call `client.boot`.
    pub reset: bool,
}

/// The type of an event, and its `data`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", content = "data")]
pub enum EventBody {
    #[serde(rename = "workspace.updated")]
    WorkspaceUpdated { workspace: Workspace },
    #[serde(rename = "user.created")]
    UserCreated { user: User },
    #[serde(rename = "user.updated")]
    UserUpdated { user: User },
    /// They are out of this workspace. What they wrote stays.
    #[serde(rename = "user.deactivated")]
    UserDeactivated { user: User },
    /// `thread` is there when it is a reply: what the thread is now.
    #[serde(rename = "message.created")]
    MessageCreated { message: Message, thread: Option<ThreadState> },
    #[serde(rename = "message.updated")]
    MessageUpdated { message: Message, thread: Option<ThreadState> },
    /// `message` is what is left of it.
    #[serde(rename = "message.deleted")]
    MessageDeleted { message: Message, thread: Option<ThreadState> },
    #[serde(rename = "reaction.added")]
    ReactionAdded { channel_id: i64, message_id: i64, emoji: String, user_id: i64 },
    #[serde(rename = "reaction.removed")]
    ReactionRemoved { channel_id: i64, message_id: i64, emoji: String, user_id: i64 },
    #[serde(rename = "channel.created")]
    ChannelCreated { channel: Channel },
    #[serde(rename = "channel.updated")]
    ChannelUpdated { channel: Channel },
    #[serde(rename = "channel.archived")]
    ChannelArchived { channel: Channel },
    #[serde(rename = "channel.unarchived")]
    ChannelUnarchived { channel: Channel },
    /// `by_user_id` is who did it: the person who joined, or who added them.
    #[serde(rename = "member.joined")]
    MemberJoined { channel: Channel, user_id: i64, by_user_id: i64 },
    /// `by_user_id` is who did it: the person who left, or who took them out.
    #[serde(rename = "member.left")]
    MemberLeft { channel: Channel, user_id: i64, by_user_id: i64 },
    /// Your own place in a channel.
    #[serde(rename = "read.updated")]
    ReadUpdated { membership: Membership },
    /// What you hear of: your own level, and your place in the channel when it was about one.
    #[serde(rename = "notify.updated")]
    NotifyUpdated { notify: Notify, membership: Option<Membership> },
    /// Somebody writes in a channel. It goes to the others in it, and holds for 5 seconds. Never stored.
    #[serde(rename = "typing")]
    Typing { channel_id: i64, user_id: i64 },
    /// Everybody who is there. It takes the place of the list before it. Never stored.
    #[serde(rename = "presence")]
    Presence { active_user_ids: Vec<i64> },
    /// Everything up to `seq` has been sent. Never stored.
    #[serde(rename = "ping")]
    Ping { version: String },
    /// Call `client.boot` again. Never stored.
    #[serde(rename = "reset")]
    Reset {},
}
