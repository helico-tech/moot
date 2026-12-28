use schemars::{JsonSchema, Schema, SchemaGenerator};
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
    /// The place to resume from. Not on what is never stored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    /// One that you do not know.
    pub r#type: String,
    pub at: Time,
    /// What is in it depends on the type.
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

/// An event of any type, for the document.
pub(crate) fn any(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<AnyEvent>()
}

/// Some of the stored events, oldest first.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct EventPage {
    // So it never goes through `Event`.
    /// Each as it was stored. One from before an upgrade can lack a field that came later.
    #[schemars(with = "Vec<AnyEvent>")]
    pub items: Vec<Value>,
    /// The length of `items`.
    pub count: u32,
    /// The most there could be.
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
    /// The name of the workspace changed.
    #[serde(rename = "workspace.updated")]
    WorkspaceUpdated {
        /// What it is now.
        workspace: Workspace,
    },
    /// Somebody joined the workspace, or a bot was made.
    #[serde(rename = "user.created")]
    UserCreated {
        /// Who it is.
        user: User,
    },
    /// A name, a handle, a picture, a status or a role changed, or somebody is back.
    #[serde(rename = "user.updated")]
    UserUpdated {
        /// What they are now.
        user: User,
    },
    /// They are out of this workspace. What they wrote stays.
    #[serde(rename = "user.deactivated")]
    UserDeactivated {
        /// What they are now.
        user: User,
    },
    /// Somebody wrote a message or a reply.
    #[serde(rename = "message.created")]
    MessageCreated {
        /// The message as it was sent, or as the last edit or the deletion left it. Reactions and replies come as events of their own.
        message: Message,
        /// When it is a reply: what its thread is now. Else `null`.
        thread: Option<ThreadState>,
    },
    /// A message was edited, or a file was taken out of it.
    #[serde(rename = "message.updated")]
    MessageUpdated {
        /// What it is now.
        message: Message,
        /// When it is a reply: what its thread is now. Else `null`.
        thread: Option<ThreadState>,
    },
    /// A message was deleted.
    #[serde(rename = "message.deleted")]
    MessageDeleted {
        /// What is left of it: no text and no files.
        message: Message,
        /// When it was a reply: what its thread is now. Else `null`.
        thread: Option<ThreadState>,
    },
    /// Somebody added an emoji to a message.
    #[serde(rename = "reaction.added")]
    ReactionAdded {
        /// Where the message stands.
        channel_id: i64,
        /// The message that it is on.
        message_id: i64,
        /// One emoji, as text.
        emoji: String,
        /// Who reacted.
        user_id: i64,
    },
    /// Somebody took their emoji off a message.
    #[serde(rename = "reaction.removed")]
    ReactionRemoved {
        /// Where the message stands.
        channel_id: i64,
        /// The message that it was on.
        message_id: i64,
        /// One emoji, as text.
        emoji: String,
        /// Whose it was.
        user_id: i64,
    },
    /// Somebody made a channel, or wrote to somebody for the first time.
    #[serde(rename = "channel.created")]
    ChannelCreated {
        /// The new one, without `me`.
        channel: Channel,
    },
    /// The name or the topic of a channel changed.
    #[serde(rename = "channel.updated")]
    ChannelUpdated {
        /// What it is now, without `me`.
        channel: Channel,
    },
    /// Nobody can write in the channel any more. Everyone who could read it still can.
    #[serde(rename = "channel.archived")]
    ChannelArchived {
        /// What it is now, without `me`.
        channel: Channel,
    },
    /// People can write in the channel again.
    #[serde(rename = "channel.unarchived")]
    ChannelUnarchived {
        /// What it is now, without `me`.
        channel: Channel,
    },
    /// Somebody is in a channel from now on.
    #[serde(rename = "member.joined")]
    MemberJoined {
        /// What it is now, without `me`.
        channel: Channel,
        /// Who is in it.
        user_id: i64,
        /// Who did it: the same person, or who added them.
        by_user_id: i64,
    },
    /// Somebody is not in a channel any more.
    #[serde(rename = "member.left")]
    MemberLeft {
        /// What it is now, without `me`.
        channel: Channel,
        /// Who is out.
        user_id: i64,
        /// Who did it: the same person, or who took them out.
        by_user_id: i64,
    },
    /// You read further in a channel, here or somewhere else.
    #[serde(rename = "read.updated")]
    ReadUpdated {
        /// Your own place in the channel now.
        membership: Membership,
    },
    /// You chose what you hear of, for all channels or for one.
    #[serde(rename = "notify.updated")]
    NotifyUpdated {
        /// The level for channels without their own.
        notify: Notify,
        /// Your place in the channel, when it was about one. Else `null`.
        membership: Option<Membership>,
    },
    /// Somebody writes in a channel. It goes to the others in it, and holds for 5 seconds. Never stored.
    #[serde(rename = "typing")]
    Typing {
        /// Where they write.
        channel_id: i64,
        /// Who writes.
        user_id: i64,
    },
    /// Everybody who is there. It takes the place of the list before it. Never stored.
    #[serde(rename = "presence")]
    Presence {
        /// All of them. Every other person is away.
        active_user_ids: Vec<i64>,
    },
    /// Everything up to `seq` has been sent. Never stored.
    #[serde(rename = "ping")]
    Ping {
        /// Of the server. Another one than before: it was upgraded.
        version: String,
    },
    /// Call `client.boot` again. Never stored.
    #[serde(rename = "reset")]
    Reset {},
}
