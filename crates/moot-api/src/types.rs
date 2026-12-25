use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// An input or an output without fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// Unix milliseconds, UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
#[schemars(inline, extend("format" = "unix-ms"))]
pub struct Time(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum UserKind {
    Human,
    Bot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    Public,
    Private,
    Dm,
}

/// Which messages somebody hears of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Notify {
    All,
    Mentions,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Workspace {
    pub name: String,
    /// The channel where everyone starts.
    pub general_id: i64,
    pub created_at: Time,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerInfo {
    /// The workspace's name. `null` until it is set up.
    pub name: Option<String>,
    pub version: String,
    /// Whether nobody has an account yet: the setup link makes the first one.
    pub needs_setup: bool,
    /// How many characters a new password must have.
    pub min_password: u32,
}

/// A person or a bot, as everyone sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct User {
    pub id: i64,
    pub kind: UserKind,
    pub handle: String,
    pub name: String,
    pub role: Role,
    /// Empty when it is not set.
    pub status: String,
    /// From the server's root: `/files/12/anna.png`.
    pub avatar_url: Option<String>,
    pub created_at: Time,
    /// Set: they cannot sign in and are not offered for mentions. Their messages stay.
    pub deactivated_at: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Me {
    pub user: User,
    /// The level for channels without their own.
    pub notify: Notify,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Channel {
    pub id: i64,
    pub kind: ChannelKind,
    /// Without `#`. `null` for a direct message.
    pub name: Option<String>,
    pub topic: String,
    pub created_by: i64,
    pub created_at: Time,
    pub archived_at: Option<Time>,
    /// People and bots, not the deactivated.
    pub member_count: u32,
    /// For a direct message only: sorted, you included.
    pub member_ids: Option<Vec<i64>>,
    /// The newest message, replies included. `null` when there is none.
    pub last_message_id: Option<i64>,
    pub last_message_at: Option<Time>,
    /// Left out in events, and when you are not a member.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub me: Option<Membership>,
}

/// Your own place in a channel. Nobody sees another person's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Membership {
    pub channel_id: i64,
    pub last_read_id: i64,
    /// `null`: the level of `Me`.
    pub notify: Option<Notify>,
    /// 100 means "100 or more".
    pub unread_count: u32,
    /// 100 means "100 or more".
    pub mention_count: u32,
    /// Roots of the threads with replies in `mention_count`.
    pub unread_thread_ids: Vec<i64>,
    /// The channel's newest message when these counts were made; 0 when there was none.
    pub counted_to: i64,
}

/// Somebody in a channel, as the others see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Member {
    pub user_id: i64,
    pub joined_at: Time,
}

// One page of a list. Not `///`: schemars would copy it for every list as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "{T}List")]
pub struct List<T> {
    pub items: Vec<T>,
    /// The length of `items`.
    pub count: u32,
    /// The most there could be.
    pub limit: u32,
    /// Whether more exist.
    pub truncated: bool,
    /// Send it back as `cursor` for the next page. `null` on the last one.
    pub next_cursor: Option<String>,
}

/// A person's or a bot's id, or their handle.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "expected somebody's id or their handle")]
pub enum UserRef {
    Id(i64),
    Handle(String),
}

/// A channel's id, or its name.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "expected a channel's id or its name")]
pub enum ChannelRef {
    Id(i64),
    Name(String),
}

/// All that a client starts with, as it was at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Boot {
    pub me: Me,
    pub workspace: Workspace,
    /// Everyone, the deactivated too.
    pub users: Vec<User>,
    /// Yours, archived ones and direct messages too, each with `me`.
    pub channels: Vec<Channel>,
    /// Every other person is away. Bots have no presence.
    pub active_user_ids: Vec<i64>,
    /// Open the event stream with `since` = this.
    pub seq: i64,
    /// The server's.
    pub version: String,
    /// The most characters in a message.
    pub max_message: u32,
    /// The most bytes in a file.
    pub max_upload: u64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompleteSetup {
    /// What stands behind `#` in the setup link
    pub token: String,
    pub workspace_name: String,
    /// What people type after @ to mention you
    pub handle: String,
    pub name: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Login {
    pub handle: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateWorkspace {
    /// The new name
    pub name: String,
}

/// How long a page of a list is when nobody says so.
fn page() -> u32 {
    200
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListUsers {
    /// How many at once, 1000 at most
    #[serde(default = "page")]
    pub limit: u32,
    /// The next_cursor of the page before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowUser {
    /// A handle, or an id
    pub user: UserRef,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListMembers {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// How many at once, 1000 at most
    #[serde(default = "page")]
    pub limit: u32,
    /// The next_cursor of the page before
    pub cursor: Option<String>,
}
