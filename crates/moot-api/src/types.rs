use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// An input without fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// It is done, and there is nothing to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Done {}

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

/// Which messages of one channel somebody hears of. `default`: those that they hear of in every channel without a level of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    All,
    Mentions,
    None,
    Default,
}

/// Whether somebody is there. Bots have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    Active,
    Away,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Workspace {
    /// On the server. What a browser keeps for this workspace is under it.
    pub id: i64,
    /// What stands behind the server's address: `harbour-bikes`.
    pub address: String,
    pub name: String,
    /// The channel where everyone starts.
    pub general_channel_id: i64,
    pub created_at: Time,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerInfo {
    pub version: String,
    /// Whether nobody has an account yet: the setup link makes the first one.
    pub needs_setup: bool,
    /// The address to open instead, when nobody can sign in at the one that this was asked at: passkeys do not work there.
    pub open_url: Option<String>,
    /// What the login provider is called, with which one can sign in too. `null` when there is none.
    pub provider: Option<String>,
    /// Whom one can sign in as. `null`, but for `moot serve --demo`.
    pub demo: Option<Vec<DemoPerson>>,
}

/// Somebody of the made-up team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DemoPerson {
    /// Of their `User` in the oldest of their workspaces, for the colour of the face.
    pub id: i64,
    pub handle: String,
    pub name: String,
    pub role: Role,
}

/// A person on this server. In each workspace that they are in they are a `User`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Account {
    pub id: i64,
    /// The same in every workspace.
    pub handle: String,
    pub name: String,
    pub server_admin: bool,
    pub created_at: Time,
}

/// A workspace that you are in, and whether something is new there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MyWorkspace {
    pub id: i64,
    /// What stands behind the server's address: `harbour-bikes`.
    pub address: String,
    pub name: String,
    pub role: Role,
    /// Whether one of your channels has something new, but for those of which you hear nothing.
    pub unread: bool,
    /// The messages for you in the same channels. 100 means "100 or more".
    pub mention_count: u32,
}

/// A workspace as whoever runs the server sees it: not what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerWorkspace {
    pub id: i64,
    pub address: String,
    pub name: String,
    /// Bots are not counted.
    pub people_count: u32,
    pub created_at: Time,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccountShown {
    pub account: Account,
    /// Whether you can sign in with the login provider of this server.
    pub connected: bool,
    /// Those that you are in, by name.
    pub workspaces: Vec<MyWorkspace>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SetupDone {
    pub account: Account,
    pub workspace: MyWorkspace,
}

/// What the browser needs to make a passkey, or to use one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Start {
    /// To send back with what the browser answers: within 5 minutes, and once.
    pub attempt: String,
    /// What `navigator.credentials` takes, in the JSON form of the standard.
    pub options: Map<String, Value>,
}

/// Where the browser goes next, to come to the login provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToProvider {
    /// A path of this server. It works once, within 5 minutes, and in this browser only.
    pub url: String,
}

/// One of your passkeys. moot has only its public half.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Passkey {
    pub id: i64,
    pub name: String,
    /// Whether this session was last opened with it.
    pub current: bool,
    /// The host name it was made at. It works nowhere else.
    pub host: String,
    /// Whether that is the one that this was asked at.
    pub works_here: bool,
    pub created_at: Time,
    pub last_used_at: Time,
}

/// A browser where you are signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Session {
    pub id: i64,
    /// What the browser said it is, its first 300 characters.
    pub user_agent: String,
    /// The passkey that it was last opened with. `null`: it was a sign-in link, or that passkey is gone.
    pub passkey_id: Option<i64>,
    pub created_at: Time,
    pub last_used_at: Time,
    /// Whether it is the one that asks.
    pub current: bool,
}

/// An account as whoever runs the server sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerAccount {
    pub id: i64,
    /// The same in every workspace.
    pub handle: String,
    pub name: String,
    pub server_admin: bool,
    pub created_at: Time,
    /// Of the workspaces that they are in.
    pub workspace_addresses: Vec<String>,
    /// When a session of theirs was last used, to the hour. `null`: they are signed in nowhere.
    pub last_used_at: Option<Time>,
}

/// A link that signs one browser in, once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SignInLink {
    /// The link itself. It is told only here.
    pub url: String,
    pub expires_at: Time,
    /// Whom it signs in.
    pub handle: String,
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
    /// A path from the root of the server: `/harbour-bikes/files/12/anna.png`.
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
    /// `default`: the level of `Me`.
    pub notify: Level,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Message {
    /// Also the order of messages.
    pub id: i64,
    pub channel_id: i64,
    pub user_id: i64,
    /// Markdown. Empty when it was deleted, or when it is only files.
    pub text: String,
    /// The root message, when this is a reply.
    pub thread_id: Option<i64>,
    /// What the sender gave, to know its own message by.
    pub nonce: Option<String>,
    pub created_at: Time,
    pub edited_at: Option<Time>,
    /// Set: it shows only because it has replies.
    pub deleted_at: Option<Time>,
    /// The replies that are not deleted.
    pub reply_count: u32,
    pub last_reply_at: Option<Time>,
    /// Up to 3 people who replied, latest first.
    pub reply_user_ids: Vec<i64>,
    /// In the order in which `message.send` named them.
    pub files: Vec<File>,
    /// In the order each emoji was first used.
    pub reactions: Vec<Reaction>,
    /// Members named in the text, `@channel` written out: mark these.
    pub named_user_ids: Vec<i64>,
    /// Everyone this message is for. Look here to know whether it is for you.
    pub for_user_ids: Vec<i64>,
}

/// What a root message shows of its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThreadState {
    /// The root message.
    pub id: i64,
    pub reply_count: u32,
    pub last_reply_at: Option<Time>,
    /// Up to 3 people who replied, latest first.
    pub reply_user_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reaction {
    pub emoji: String,
    /// In the order they reacted.
    pub user_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct File {
    pub id: i64,
    pub user_id: i64,
    /// `null` until it is sent.
    pub message_id: Option<i64>,
    pub name: String,
    pub r#type: String,
    /// In bytes.
    pub size: u64,
    /// Of an image, as it is shown.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A path from the root of the server: `/harbour-bikes/files/12/plan.pdf`.
    pub url: String,
    pub created_at: Time,
}

/// A part of a conversation, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MessagePage {
    pub items: Vec<Message>,
    /// The length of `items`.
    pub count: u32,
    /// The most there could be.
    pub limit: u32,
    pub has_older: bool,
    pub has_newer: bool,
    /// The message that a thread hangs on. `null` for a channel.
    pub root: Option<Message>,
}

/// A link that lets people in. The link itself is told only once, to whoever makes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Invite {
    pub id: i64,
    pub created_by: i64,
    pub created_at: Time,
    pub expires_at: Time,
    pub max_uses: u32,
    /// How many have joined with it.
    pub uses: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewInvite {
    pub invite: Invite,
    /// The link to send. It is told only here.
    pub url: String,
}

/// What a program signs in with, in this workspace only. The secret itself is told once, when it is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Token {
    pub id: i64,
    /// Whom it acts as.
    pub user_id: i64,
    pub name: String,
    pub created_by: i64,
    pub created_at: Time,
    /// To the hour. `null`: never.
    pub last_used_at: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewToken {
    pub token: Token,
    /// What the program sends: `Authorization: Bearer moot_…`. It is told only here.
    pub secret: String,
}

/// Which way the messages go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum WebhookKind {
    Incoming,
    Outgoing,
}

/// Incoming: an address where another tool posts into a channel. Outgoing: an address that moot sends its events to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Webhook {
    pub id: i64,
    pub kind: WebhookKind,
    pub name: String,
    /// Incoming: where it posts.
    pub channel_id: Option<i64>,
    /// Incoming: the bot that its messages are from.
    pub user_id: Option<i64>,
    /// Outgoing: where the events go. Never the whole address, which is often a secret.
    pub host: Option<String>,
    /// An outgoing one works for as long as this person is an admin.
    pub created_by: i64,
    pub created_at: Time,
}

/// What it is used with is told only here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewWebhook {
    pub webhook: Webhook,
    /// Incoming: where the other tool posts `{"text": "…"}`.
    pub post_url: Option<String>,
    /// Outgoing: the key that moot signs with, `whsec_…`. A library for Standard Webhooks checks with it that an event is from moot.
    pub secret: Option<String>,
}

/// What an invite link is for, as whoever has the link sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InviteShown {
    pub workspace_name: String,
    /// The name of the person who made it.
    pub invited_by_name: String,
    pub expires_at: Time,
    /// Whether the account that is signed in here is in the workspace already.
    pub me: Standing,
}

/// Where somebody stands with a workspace: never there, in it, or taken out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    None,
    In,
    Out,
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
#[serde(untagged)]
pub enum UserRef {
    Id(i64),
    Handle(String),
}

/// A channel's id, or its name.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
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
pub struct StartSetup {
    /// What stands behind `#` in the setup link
    pub token: String,
    pub workspace_name: String,
    /// Where it is: 2 to 32 small letters, digits and dashes. It cannot be changed later
    pub workspace_address: String,
    pub name: String,
    /// What people type after @ to mention you
    pub handle: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Finish {
    /// What the start answered
    pub attempt: String,
    /// What the browser answered, in the JSON form of the standard
    pub credential: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseSignInLink {
    /// What stands behind `#` in the sign-in link
    pub token: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseProvider {
    /// Where to come back to: a path of this server
    #[serde(default = "the_start")]
    pub to: String,
}

fn the_start() -> String {
    "/".into()
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickDemoPerson {
    /// Of somebody of the made-up team
    pub handle: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeSession {
    /// Its id, from the list
    pub session_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateAccount {
    /// What people type after @ to mention you
    pub handle: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListAccounts {
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// The next_cursor of the page before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetServerAdmin {
    /// Whose account it is: their handle, and never an id
    pub account: String,
    pub server_admin: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeSignInLink {
    /// Whom it signs in: their handle, and never an id. Without it: you
    pub account: Option<String>,
}

/// How a passkey is called when nobody says so.
fn a_passkey() -> String {
    "Passkey".into()
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinishPasskey {
    /// What the start answered
    pub attempt: String,
    /// What the browser answered, in the JSON form of the standard
    pub credential: Map<String, Value>,
    /// What to call it, such as "Safari on Mac"
    #[serde(default = "a_passkey")]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePasskey {
    /// Its id, from the list
    pub passkey_id: i64,
    /// The new name
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletePasskey {
    /// Its id, from the list
    pub passkey_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWorkspace {
    pub name: String,
    /// 2 to 32 small letters, digits and dashes. It cannot be changed later
    pub address: String,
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
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// The next_cursor of the page before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneUser {
    /// A handle, or an id
    pub user: UserRef,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateUser {
    /// The new name, in this workspace
    pub name: Option<String>,
    /// A new handle for a bot. People change theirs in their account
    pub handle: Option<String>,
    /// What they are doing. An empty one takes the status away
    pub status: Option<String>,
    /// A picture that you uploaded: its id. PNG, JPEG, GIF or WebP, at most 2 MB
    pub avatar_id: Option<i64>,
    /// Takes the picture away
    #[serde(default)]
    pub remove_avatar: bool,
    /// What to hear of in channels without a level of their own: every message, only what is for you, or nothing
    pub notify: Option<Notify>,
    /// A bot, when you are an admin. Without it: you
    pub user: Option<UserRef>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRole {
    /// A handle, or an id
    pub user: UserRef,
    /// What they are from now on. Only an owner can make another owner
    pub role: Role,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBot {
    /// What people type after @ to mention it
    pub handle: String,
    /// What stands above its messages
    pub name: String,
}

/// Who can read a new channel: everyone, or only the people in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NewChannelKind {
    #[default]
    Public,
    Private,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateChannel {
    /// Letters, numbers, dashes and underscores
    pub name: String,
    /// Whether everyone can find and read it, or only the people in it
    #[serde(default)]
    pub kind: NewChannelKind,
    /// What it is for
    #[serde(default)]
    pub topic: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListChannels {
    /// Also the archived ones
    #[serde(default)]
    pub include_archived: bool,
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// The next_cursor of the page before
    pub cursor: Option<String>,
}

/// For what needs nothing but the channel.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneChannel {
    /// The channel's name, or its id
    pub channel: ChannelRef,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateChannel {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// The new name
    pub name: Option<String>,
    /// What it is for. An empty one takes the topic away
    pub topic: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListMembers {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// The next_cursor of the page before
    pub cursor: Option<String>,
}

/// Somebody in a channel, or somebody who will be.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneMember {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// The person's handle, or their id
    pub user: UserRef,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenDm {
    /// Their handles, or their ids: 1 to 8. You are in it anyway
    pub users: Vec<UserRef>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendMessage {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// What it says, in Markdown
    #[serde(default)]
    pub text: String,
    /// A message's id: this answers it, in its thread
    pub thread_id: Option<i64>,
    /// Ids of files that you uploaded and have not sent yet, 10 at most, in the order in which they are to stand. With one the text may be empty
    #[serde(default)]
    pub file_ids: Vec<i64>,
    /// Any text of your own, up to 64 characters, another one for each message. With it the same message is sent only once
    pub nonce: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneFile {
    pub file_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteFile {
    pub file_id: i64,
    /// Only when no message has it yet. One that was sent stays
    #[serde(default)]
    pub only_unsent: bool,
}

/// How many messages are read when nobody says so.
fn fifty() -> u32 {
    50
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListMessages {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// A message's id: its replies, and not the channel's own messages
    pub thread_id: Option<i64>,
    /// A message's id: the newest ones before it
    pub before: Option<i64>,
    /// A message's id: the oldest ones after it
    pub after: Option<i64>,
    /// A message's id: that one, with those before and after it
    pub around: Option<i64>,
    /// How many at once
    #[serde(default = "fifty")]
    #[schemars(range(min = 1, max = 200))]
    pub limit: u32,
}

/// How many messages a search gives when nobody says so.
fn twenty() -> u32 {
    20
}

/// What to look for, and where.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchMessages {
    /// Words, and "words in a row" between double quotes. A message has to have all of them. A word also finds longer ones that
    /// start with it
    pub query: String,
    /// Only in this channel: its name, or its id
    pub channel: Option<ChannelRef>,
    /// Only what this person or bot wrote: a handle, or an id
    pub author: Option<UserRef>,
    /// Only what was sent from this moment on
    pub from: Option<Time>,
    /// Only what was sent before this moment
    pub to: Option<Time>,
    /// How many at once
    #[serde(default = "twenty")]
    #[schemars(range(min = 1, max = 100))]
    pub limit: u32,
    /// The `next_cursor` of the page before
    pub cursor: Option<String>,
}

/// A place in a channel: everything up to it has been read.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRead {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// The last message that you have read. Without one: the newest of the channel
    pub message_id: Option<i64>,
}

/// What you want to hear of a channel.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetNotify {
    /// The channel's name, or its id
    pub channel: ChannelRef,
    /// Every message, only what is for you, or nothing. With `default`, or without it: your level for all channels
    pub notify: Option<Level>,
}

/// How many events are read when nobody says so.
fn hundred() -> u32 {
    100
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListEvents {
    /// The seq of the answer before: what happened after it. Without one: nothing yet, and the seq to go on from
    pub since: Option<i64>,
    /// How many at once
    #[serde(default = "hundred")]
    #[schemars(range(min = 1, max = 500))]
    pub limit: u32,
}

/// For what needs nothing but the message.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneMessage {
    /// Its id
    pub message_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditMessage {
    /// Its id
    pub message_id: i64,
    /// What it says from now on, in Markdown
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReactToMessage {
    /// Its id
    pub message_id: i64,
    /// One emoji: 🎉
    pub emoji: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPresence {
    /// Whether you are there. It says so for 10 minutes, as long as an event stream of yours is open
    pub state: Presence,
}

/// How many days an invite works when nobody says so.
fn week() -> u32 {
    7
}

/// How many people can use an invite when nobody says so.
fn ten() -> u32 {
    10
}

/// What a browser asks its push service with.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PushKey {
    /// In base64url: the `applicationServerKey`
    pub key: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscribePush {
    /// Where the push service takes them, from the browser's subscription
    pub endpoint: String,
    /// The browser's public key, in base64url
    pub p256dh: String,
    /// The secret that goes with it, in base64url
    pub auth: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribePush {
    /// The one that the browser subscribed with
    pub endpoint: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInvite {
    /// How many days it works
    #[serde(default = "week")]
    #[schemars(range(min = 1, max = 30))]
    pub days: u32,
    /// How many people can use it
    #[serde(default = "ten")]
    #[schemars(range(min = 1, max = 100))]
    pub max_uses: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeInvite {
    /// Its id, from the list
    pub invite_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowInvite {
    /// What stands behind `#` in the invite link
    pub token: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JoinInvite {
    /// What stands behind `#` in the invite link
    pub token: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartInvite {
    /// What stands behind `#` in the invite link
    pub token: String,
    pub name: String,
    /// What people type after @ to mention you
    pub handle: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateToken {
    /// What it is for, such as "laptop"
    pub name: String,
    /// A bot, when it is for one. Only an admin can do that
    pub user: Option<UserRef>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListTokens {
    /// A bot, to see its tokens. Only an admin can do that
    pub user: Option<UserRef>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeToken {
    /// Its id, from the list
    pub token_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWebhook {
    /// Whether it posts into a channel, or gets the events of the workspace
    pub kind: WebhookKind,
    /// What stands above its messages. An outgoing one is called as its host without it
    pub name: Option<String>,
    /// Incoming: the channel it posts in, by name or id
    pub channel: Option<ChannelRef>,
    /// Outgoing: where the events go, with https:// or http://
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteWebhook {
    /// Its id, from the list
    pub webhook_id: i64,
}
