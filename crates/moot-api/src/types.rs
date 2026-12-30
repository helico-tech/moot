use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Prove;

/// An input without fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// The same, for what somebody says yes to in the browser.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OnlyQuestion {
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

/// It is done, and there is nothing to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Done {}

/// What a page can tell its own server about a failure. No message, address or stack trace.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportFailure {
    /// What broke in the browser
    #[schemars(extend("enum" = ReportFailure::KINDS))]
    pub kind: String,
    /// The route pattern, without the workspace or any values
    #[schemars(extend("enum" = ReportFailure::PAGES))]
    pub page: String,
    /// The JavaScript error name, or other
    pub error: String,
    /// A file of this web app, line and column, as /assets/index-example.js:1:42
    pub location: Option<String>,
    /// The built entry script of the page, as /assets/index-example1.js
    pub build: Option<String>,
    /// Whether this page is from before an upgrade
    #[schemars(extend("enum" = ReportFailure::VERSIONS))]
    pub version: String,
    /// For an unreadable answer, the number in its x-request-id header
    pub request: Option<crate::Number>,
}

impl ReportFailure {
    pub const KINDS: &[&str] = &["crash", "uncaught", "asset", "answer"];
    pub const VERSIONS: &[&str] = &["this", "older"];
    /// Compared with the routes in the web app by places.test.ts.
    #[rustfmt::skip]
    pub const PAGES: &[&str] = &[
        "/", "/*", "/setup", "/login", "/link", "/account/allow", "/account/tokens",
        "/kit/foundations", "/kit/controls", "/kit/lists", "/kit/messages", "/kit/overlays", "/kit/dialogs",
        "/server", "/server/workspaces", "/server/people", "/server/actions", "/server/health", "/server/*",
        "/invite", "/channels", "/search", "/files/*",
        "/c/:channel", "/c/:channel/people", "/c/:channel/t/:root", "/c/:channel/u/:user",
        "/settings", "/settings/profile", "/settings/account", "/settings/notifications", "/settings/tokens",
        "/settings/people", "/settings/invites", "/settings/bots", "/settings/webhooks", "/settings/workspace", "/settings/actions",
    ];
}

/// Unix milliseconds, UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
#[schemars(inline, extend("format" = "unix-ms"))]
pub struct Time(pub i64);

/// What somebody may do in a workspace. An admin runs it, and so does an owner, who also makes other owners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

/// A person, or a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum UserKind {
    Human,
    Bot,
}

/// Everyone in the workspace can read a public one, and only its members a private one and a direct message, `dm`.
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
    /// What people see.
    pub name: String,
    /// The channel where everyone starts.
    pub general_channel_id: i64,
    pub created_at: Time,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerInfo {
    /// Of moot, such as `0.7.0`.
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

/// How the server is, without names, addresses or secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerCheck {
    /// The text of `moot server check`, ready to paste into a bug report.
    pub report: String,
    /// The version of moot that is running.
    pub version: String,
    /// When this server started.
    pub started_at: Time,
    /// How many are connected now.
    pub connected: u64,
    /// Free space and what takes up room beside the workspaces, in bytes.
    pub disk: DiskCheck,
    /// Space and time for each workspace, by id.
    pub workspaces: Vec<WorkspaceCheck>,
    /// Pushes since the server started, by service.
    pub pushes: Vec<PushCheck>,
    /// Deliveries since the server started, by workspace and webhook.
    pub webhooks: Vec<WebhookCheck>,
    /// Sign-ins since the server started. `null` without a login provider.
    pub provider: Option<ProviderCheck>,
    /// Where the settings came from, without their values.
    pub settings: ServerSettings,
    /// What is wrong now. Empty when all is well.
    pub wrong: Vec<Wrong>,
    /// How much the server logs now.
    pub log: LogLevels,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiskCheck {
    /// Bytes available on the data disk. `null` when not known.
    pub free: Option<u64>,
    /// Bytes of the server database.
    pub server: u64,
    /// Bytes of log files.
    pub log: u64,
    /// Bytes of database copies made before upgrades.
    pub copies: u64,
    /// Bytes set aside in `before-0.4.0`.
    pub before: u64,
    /// Bytes of backups kept in the data folder.
    pub backups: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceCheck {
    /// The workspace on this server.
    pub id: i64,
    /// Bytes of the workspace database.
    pub database: u64,
    /// Bytes of its write-ahead log.
    pub wal: u64,
    /// Bytes of uploaded files.
    pub files: u64,
    /// The slowest operation of the last hour, or `null` when there was none.
    pub slowest_op: Option<String>,
    /// How long it took, in milliseconds.
    pub slowest_ms: u64,
    /// The longest wait for this database in the last hour, in milliseconds.
    pub longest_wait_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PushCheck {
    /// The push service, or `none` when there is no subscription.
    pub service: String,
    /// How many pushes the service accepted.
    pub sent: u64,
    /// How many tries failed.
    pub failed: u64,
    /// Why moot did not try, and how often.
    pub skipped: Vec<PushSkipped>,
    /// When the service last accepted a push, or `null` if none.
    pub last_sent_at: Option<Time>,
    /// How many browsers have pushes on.
    pub browsers: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PushSkipped {
    /// Why the push was skipped, as in the log.
    #[schemars(extend("enum" = ["looking", "resting", "no_subscription", "deleted", "signed_out", "gone", "too_many"]))]
    pub reason: String,
    /// How often it was skipped for this reason.
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WebhookCheck {
    /// The workspace on this server.
    pub workspace_id: i64,
    /// The webhook in that workspace.
    pub id: i64,
    /// How many deliveries arrived.
    pub sent: u64,
    /// How many tries failed.
    pub failed: u64,
    /// How many events still have to go out.
    pub waiting: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProviderCheck {
    /// How many sign-ins began.
    pub begun: u64,
    /// How often the browser came back from the login provider.
    pub returned: u64,
    /// How many sign-ins worked.
    pub done: u64,
    /// How many failed.
    pub failed: u64,
    /// When a sign-in last worked, or `null` if none.
    pub last_done_at: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerSettings {
    /// Which settings file was read, or `null` if none.
    pub file: Option<String>,
    /// Only settings that did not come from the defaults.
    pub settings: Vec<SettingSource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SettingSource {
    /// The key in `config.toml`.
    pub name: String,
    /// Where it came from, without the value.
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Wrong {
    /// What is wrong now.
    #[schemars(extend("enum" = [
        "disk_low", "disk_full", "not_writable", "no_https", "push_fails", "webhook_fails", "webhook_busy",
        "provider_fails", "log_not_written", "last_stop_unclean",
    ]))]
    pub what: String,
    /// What to do about it.
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LogLevels {
    /// The levels in effect, as in the `log` setting.
    pub log: String,
    /// How long a request has to take to count as slow, as in `log_slow`.
    pub slow: String,
    /// The account that asked to log more. `null` without a temporary change.
    pub by_id: Option<i64>,
    /// When the log goes back to its settings. `null` without a temporary change.
    pub expires_at: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    /// The name of the event in the log.
    pub event: String,
    /// How serious it is.
    #[schemars(extend("enum" = ["warn", "error"]))]
    pub level: String,
    /// When it first happened.
    pub first_at: Time,
    /// When it last happened.
    pub last_at: Time,
    /// How often it happened.
    pub count: u64,
    /// The last line for this problem.
    pub line: String,
    /// The last 20 request numbers for this problem, newest last.
    pub requests: Vec<crate::Number>,
}

/// Somebody of the made-up team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DemoPerson {
    /// Of their `User` in the oldest of their workspaces, for the colour of the face.
    pub id: i64,
    /// What `auth.demo` takes.
    pub handle: String,
    /// What people see.
    pub name: String,
    /// In the oldest of their workspaces.
    pub role: Role,
}

/// A person on this server. In each workspace that they are in they are a `User`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Account {
    /// On the server. It is not that of a `User`.
    pub id: i64,
    /// The same in every workspace.
    pub handle: String,
    /// What they are called in a workspace that they come into. In each one they can change it.
    pub name: String,
    /// Whether they look after the server.
    pub server_admin: bool,
    pub created_at: Time,
}

/// A workspace that you are in, and whether something is new there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MyWorkspace {
    /// On the server.
    pub id: i64,
    /// What stands behind the server's address: `harbour-bikes`.
    pub address: String,
    /// What people see.
    pub name: String,
    /// `null` when it was deleted: only the workspace knows.
    pub role: Option<Role>,
    /// Whether one of your channels has something new, but for those of which you hear nothing.
    pub unread: bool,
    /// The messages for you in the same channels. 100 means "100 or more".
    pub mention_count: u32,
    /// `null`: it is there. Else it was deleted, and nobody can open it.
    pub deleted_at: Option<Time>,
    /// Until then a server admin can restore it.
    pub gone_at: Option<Time>,
    /// The server admin who deleted it.
    pub deleted_by_handle: Option<String>,
}

/// A workspace as whoever runs the server sees it: not what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ServerWorkspace {
    /// On the server.
    pub id: i64,
    /// What stands behind the server’s address: `harbour-bikes`.
    pub address: String,
    /// What people see.
    pub name: String,
    /// Bots are not counted.
    pub people_count: u32,
    pub created_at: Time,
    /// `null`: it is there. Else it was deleted, and nobody can open it.
    pub deleted_at: Option<Time>,
    /// Until then it can be restored.
    pub gone_at: Option<Time>,
    /// The server admin who deleted it.
    pub deleted_by_handle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccountShown {
    /// Who you are on the server.
    pub account: Account,
    /// Whether you can sign in with the login provider of this server.
    pub connected: bool,
    /// Those that you are in, by name. One that was deleted stays among them until it is gone.
    pub workspaces: Vec<MyWorkspace>,
    /// Sign-in links made for you by others in the last year, newest first.
    pub sign_in_links: Vec<LinkMade>,
    /// Whether `server.check` has something in `wrong`. Only for a server admin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_wrong: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LinkMade {
    /// When the link was made.
    pub at: Time,
    /// The account of the server admin, or none for the command line on the server.
    pub by_id: Option<i64>,
    /// Their name today, or none for the command line.
    pub by_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Action {
    /// The number of the action in this list.
    pub id: i64,
    /// When it happened.
    pub at: Time,
    /// The operation or command.
    pub op: String,
    /// The user in this workspace or account on this server, or none for the command line on the server.
    pub by_id: Option<i64>,
    /// How they asked: session, token or command.
    pub key: String,
    /// The token they used, if any.
    pub token_id: Option<i64>,
    /// The token they pressed Allow for, if any.
    pub asked_by_token_id: Option<i64>,
    /// What kind of thing they changed.
    pub on: String,
    /// Its number, unless it is private.
    pub target_id: Option<i64>,
    /// The channel, when you may see it.
    pub channel_id: Option<i64>,
    /// The new role, for a change of role.
    pub role: Option<String>,
    /// What happened, with the names of today.
    pub sentence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SetupDone {
    /// The first one, a server admin.
    pub account: Account,
    /// The first one, with you as its owner.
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

/// What a program asked for, on the page where a person says yes to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AllowShown {
    /// Its id: `token.create`.
    pub operation: String,
    /// What would be done, in the words of the operation.
    pub action: String,
    /// The name of the workspace. `null` when it is about the server.
    pub workspace_name: Option<String>,
    /// What stands behind the server’s address: `harbour-bikes`. `null` when it is about the server.
    pub workspace_address: Option<String>,
    /// To whom or to what, in names. What others wrote stands between quotes.
    pub lines: Vec<String>,
    /// The token that asked. `null`: it was a browser where you are signed in.
    pub asked_with: Option<AskedWith>,
    /// Over what it came.
    pub asked_how: AskedHow,
    /// The address that it came from.
    pub asked_from: String,
    pub asked_at: Time,
    pub expires_at: Time,
    /// What Allow asks to show. `null`: nothing any more, or nothing at all.
    pub prove: Option<Prove>,
    /// Whether there is nothing to show yet, so that a passkey has to be made first.
    pub needs_passkey: bool,
    /// The challenge of this question, when it is a passkey.
    pub start: Option<Start>,
    /// Set: it was answered already.
    pub outcome: Option<AllowOutcome>,
    /// What the operation said, when it was refused.
    pub message: Option<String>,
}

/// A token that asked for something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AskedWith {
    /// Of the token, in its workspace or at the server.
    pub token_id: i64,
    /// What the token is called.
    pub name: String,
    pub created_at: Time,
    /// Of the workspace where it is. `null`: it is one of the server.
    pub workspace_address: Option<String>,
}

/// Over what a question came: the command line, MCP, HTTP, or a page of the web app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AskedHow {
    Cli,
    Mcp,
    #[default]
    Http,
    Web,
}

/// What came of a question. `go`: now the page does the thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AllowOutcome {
    Done,
    Refused,
    No,
    Go,
}

/// What came of a yes or a no.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AllowDone {
    /// What came of it.
    pub outcome: AllowOutcome,
    /// What the operation said, when it was refused.
    pub message: Option<String>,
}

/// One of your passkeys. moot has only its public half.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Passkey {
    /// What `passkey.update` and `passkey.delete` take.
    pub id: i64,
    /// What you called it.
    pub name: String,
    /// Whether this session was last opened with it.
    pub current: bool,
    /// The host name it was made at. It works nowhere else.
    pub host: String,
    /// Whether that is the one that this was asked at. For a token: the one where people open moot.
    pub works_here: bool,
    pub created_at: Time,
    pub last_used_at: Time,
}

/// A browser where you are signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Session {
    /// What `auth.revoke_session` takes.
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
    /// On the server.
    pub id: i64,
    /// The same in every workspace.
    pub handle: String,
    /// What they are called in a workspace that they come into.
    pub name: String,
    /// Whether they look after the server.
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
    #[schemars(extend("format" = "secret"))]
    pub url: String,
    pub expires_at: Time,
    /// Whom it signs in.
    pub handle: String,
}

/// A person or a bot, as everyone sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct User {
    /// In this workspace.
    pub id: i64,
    /// A person, or a program.
    pub kind: UserKind,
    /// What people type after `@`, without it.
    pub handle: String,
    /// What stands above their messages.
    pub name: String,
    /// What they may do in this workspace.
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
    /// Who you are in this workspace.
    pub user: User,
    /// The level for channels without their own.
    pub notify: Notify,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Channel {
    /// In this workspace. Wherever a channel is asked for you can send it.
    pub id: i64,
    /// Who can find and read it: everyone, or only who is in it.
    pub kind: ChannelKind,
    /// Without `#`. `null` for a direct message.
    pub name: Option<String>,
    /// What it is for. Empty when it is not set.
    pub topic: String,
    /// The user who made it.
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
    /// How many messages somebody can read who comes in now. Left out but by `channel.show`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_count: Option<u32>,
    /// Left out in events, and when you are not a member.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub me: Option<Membership>,
}

/// Your own place in a channel. Nobody sees another person's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Membership {
    /// The channel that this is about.
    pub channel_id: i64,
    /// The last message that you have read; 0 when there was none.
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
    /// Who it is.
    pub user_id: i64,
    pub joined_at: Time,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Message {
    /// Also the order of messages.
    pub id: i64,
    /// Where it stands.
    pub channel_id: i64,
    /// Who wrote it.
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
    /// The replies that are not deleted.
    pub reply_count: u32,
    pub last_reply_at: Option<Time>,
    /// Up to 3 people who replied, latest first.
    pub reply_user_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reaction {
    /// One emoji, as text.
    pub emoji: String,
    /// In the order they reacted.
    pub user_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct File {
    /// In this workspace. `message.send` takes it in `file_ids`.
    pub id: i64,
    /// Who uploaded it.
    pub user_id: i64,
    /// `null` until it is sent.
    pub message_id: Option<i64>,
    /// With its ending: `plan.pdf`.
    pub name: String,
    /// Such as `image/png`. moot looks at the file itself first.
    pub r#type: String,
    /// In bytes.
    pub size: u64,
    /// Of a picture, in pixels, as it is shown. `null` when nobody said it.
    pub width: Option<u32>,
    /// Of a picture, in pixels, as it is shown. `null` when nobody said it.
    pub height: Option<u32>,
    /// A path from the root of the server: `/harbour-bikes/files/12/plan.pdf`.
    pub url: String,
    pub created_at: Time,
}

/// A part of a conversation, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MessagePage {
    /// The messages, or the replies of a thread without its root.
    pub items: Vec<Message>,
    /// The length of `items`.
    pub count: u32,
    /// The most there could be.
    pub limit: u32,
    /// Whether there are more before the first one.
    pub has_older: bool,
    /// Whether there are more after the last one.
    pub has_newer: bool,
    /// The message that a thread hangs on. `null` for a channel.
    pub root: Option<Message>,
}

/// A link that lets people in. The link itself is told only once, to whoever makes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Invite {
    /// What `invite.revoke` takes.
    pub id: i64,
    /// The user who made it.
    pub created_by: i64,
    pub created_at: Time,
    pub expires_at: Time,
    /// How many can join with it.
    pub max_uses: u32,
    /// How many have joined with it.
    pub uses: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewInvite {
    /// What `invite.list` shows of it.
    pub invite: Invite,
    /// The link to send. It is told only here.
    #[schemars(extend("format" = "secret"))]
    pub url: String,
}

/// What a program signs in with, in this workspace only. The secret itself is told once, when it is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Token {
    /// What `token.revoke` takes.
    pub id: i64,
    /// Whom it acts as.
    pub user_id: i64,
    /// What it is for.
    pub name: String,
    /// What it may do now.
    pub may: May,
    /// Until then it may manage, and from then on it can write. `null` when it may not.
    pub manage_until: Option<Time>,
    /// The user who made it. For a bot that is an admin.
    pub created_by: i64,
    pub created_at: Time,
    /// To the hour. `null`: never.
    pub last_used_at: Option<Time>,
    /// How many calls came with it in the last hour. A native server restart resets the count.
    /// On Cloudflare, it survives eviction but not a workspace restore.
    pub last_hour: u32,
    /// Whether it is the one that you ask with.
    pub current: bool,
}

/// What a program signs in with at the server, for your account. It opens no workspace. The secret itself is told once, when it is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccountToken {
    /// What `account.revoke_token` takes.
    pub id: i64,
    /// What it is for.
    pub name: String,
    /// What it may do now.
    pub may: May,
    /// Until then it may manage, and from then on it can write. `null` when it may not.
    pub manage_until: Option<Time>,
    pub created_at: Time,
    /// To the hour. `null`: never.
    pub last_used_at: Option<Time>,
    /// Whether it is the one that you ask with.
    pub current: bool,
}

/// What a token may do. With the first two it has the rights of a member, whatever its person is.
// `Serialize` puts the default into the schema. In this order: each may do what the one before it may.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum May {
    Read,
    #[default]
    Write,
    Manage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewToken {
    /// What `token.list` shows of it.
    pub token: Token,
    /// What the program sends: `Authorization: Bearer moot_…`. It is told only here.
    #[schemars(extend("format" = "secret"))]
    pub secret: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewAccountToken {
    /// What `account.list_tokens` shows of it.
    pub token: AccountToken,
    /// What the program sends: `Authorization: Bearer moot_server_…`. It is told only here.
    #[schemars(extend("format" = "secret"))]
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
    /// What `webhook.delete` takes.
    pub id: i64,
    /// Which way the messages go.
    pub kind: WebhookKind,
    /// What stands above its messages. An outgoing one is called after its host when nobody named it.
    pub name: String,
    /// Incoming: where it posts.
    pub channel_id: Option<i64>,
    /// Incoming: the bot that its messages are from.
    pub user_id: Option<i64>,
    /// Outgoing: where the events go. Never the whole address, which is often a secret.
    pub host: Option<String>,
    /// It works for as long as this person is an admin.
    pub created_by: i64,
    pub created_at: Time,
    /// When a post or an event last arrived. `null`: no arrival recorded.
    pub arrived_at: Option<Time>,
    /// When a post or an event last failed, even if it works again. `null`: no failure recorded.
    pub failed_at: Option<Time>,
    /// Why the last try failed. Incoming: the error code. Outgoing: the reason in the server log. `null` without a failure.
    pub reason: Option<String>,
    /// How many events still have to go out. Zero for an incoming webhook.
    pub waiting: i64,
    /// How many posts or events arrived in the last hour. A native server restart resets the count.
    /// On Cloudflare, it survives eviction and a workspace restore.
    pub last_hour: u32,
}

/// What it is used with is told only here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewWebhook {
    /// What `webhook.list` shows of it.
    pub webhook: Webhook,
    /// Incoming: where the other tool posts `{"text": "…"}`.
    #[schemars(extend("format" = "secret"))]
    pub post_url: Option<String>,
    /// Outgoing: the key that moot signs with, `whsec_…`. A library for Standard Webhooks checks with it that an event is from moot.
    #[schemars(extend("format" = "secret"))]
    pub secret: Option<String>,
}

/// What an outgoing webhook sends beside the event: where that is from, and who it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Delivered {
    /// Where it happened.
    pub workspace: SentFrom,
    /// Whether something before this event was not delivered. Then a copy that you keep is not whole: read again.
    pub missed: bool,
    /// The channel that the event is about, as it is now. `null` when it is about none.
    pub channel: Option<Channel>,
    /// The person or bot who wrote the message, reacted, joined or left, or made the channel, as they are now. `null` for the rest.
    pub user: Option<User>,
}

/// The workspace that an outgoing webhook is of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SentFrom {
    /// On the server.
    pub id: i64,
    /// What stands behind the server's address: `harbour-bikes`.
    pub address: String,
    /// What people see.
    pub name: String,
    /// The whole address: `https://chat.example.com/harbour-bikes`. That of a file in `data` joins to it.
    pub url: String,
}

/// What an invite link is for, as whoever has the link sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InviteShown {
    /// What people see.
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
    /// In the order of their ids, unless the operation says another one.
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
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum UserRef {
    Id(i64),
    Handle(String),
}

/// A channel's id, or its name. Or `@` and somebody's handle: the direct message of the two of you.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ChannelRef {
    Id(i64),
    Name(String),
}

impl ChannelRef {
    /// Whom `@tom` names.
    pub fn person(&self) -> Option<UserRef> {
        match self {
            Self::Name(text) if text.trim().starts_with('@') => Some(UserRef::Handle(text.trim().into())),
            _ => None,
        }
    }
}

/// A moment: Unix milliseconds, or a text such as `2026-03-12` or `3d`, which the server reads with its own clock.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum When {
    At(Time),
    Text(String),
}

/// All that a client starts with, as it was at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Boot {
    /// Who you are here, and what you hear of.
    pub me: Me,
    /// Where you are.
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
    /// What stands behind # in the setup link
    pub token: String,
    /// The name that people see
    pub workspace_name: String,
    /// Its place behind the address of the server: 2 to 32 small letters, digits and dashes. It cannot change later
    pub workspace_address: String,
    /// Your name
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
    /// What stands behind # in the sign-in link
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

/// The same for who is signed in.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AskProvider {
    /// Where to come back to: a path of this server
    #[serde(default = "the_start")]
    pub to: String,
    /// What stands behind # in the link to say yes, when it is for that
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowAllow {
    /// What stands behind # in the link to say yes
    pub secret: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnswerAllow {
    /// What stands behind # in the link to say yes
    pub secret: String,
    /// Yes or no
    pub allow: bool,
    /// What the challenge of this question was called
    pub attempt: Option<String>,
    /// What the browser answered to it, in the JSON form of the standard
    pub credential: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickDemoPerson {
    /// Of somebody of the made-up team
    pub handle: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeSession {
    /// The browser: the id that auth list-sessions shows
    pub session_id: i64,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateAccount {
    /// What people type after @ to mention you
    pub handle: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListProblems {
    /// The number shown under an error, such as 7k2m9xqd
    pub request: Option<crate::Number>,
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLog {
    /// A level (error, warn, info or debug) for all parts or for some, as in http=debug,push=debug
    pub log: Option<String>,
    /// How long a request has to take to count as slow, as in 200ms or 2s
    pub slow: Option<String>,
    /// How long to log more, in minutes or hours, as in 30m or 2h
    #[schemars(extend("default" = "15m"))]
    pub r#for: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListActions {
    /// Who did it: the handle or the id
    pub user: Option<UserRef>,
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListAccounts {
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetServerAdmin {
    /// A person: the handle
    pub account: String,
    /// Whether they are a server admin from now on
    pub server_admin: bool,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeSignInLink {
    /// A person: the handle [default: you]
    pub account: Option<String>,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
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
    /// What to call it, such as Safari on Mac
    #[serde(default = "a_passkey")]
    pub name: String,
}

/// For one more, by who has an account.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeepPasskey {
    /// What the start answered
    pub attempt: String,
    /// What the browser answered, in the JSON form of the standard
    pub credential: Map<String, Value>,
    /// What to call it, such as Safari on Mac
    #[serde(default = "a_passkey")]
    pub name: String,
    /// What stands behind # in the link to say yes, when it is for that
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePasskey {
    /// What to call it, such as Safari on Mac [default: the browser that makes it]
    pub name: Option<String>,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePasskey {
    /// The passkey: its id
    pub passkey_id: i64,
    /// The new name
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletePasskey {
    /// The passkey: its id
    pub passkey_id: i64,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWorkspace {
    /// The name that people see
    pub name: String,
    /// Its place behind the address of the server: 2 to 32 small letters, digits and dashes. It cannot change later
    pub address: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteWorkspace {
    /// A workspace: its address
    pub address: String,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreWorkspace {
    /// A deleted workspace: its address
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
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneUser {
    /// A person or a bot: the handle, or the id
    pub user: UserRef,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeactivateUser {
    /// A person or a bot: the handle, or the id
    pub user: UserRef,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateUser {
    /// The new name, in this workspace
    pub name: Option<String>,
    /// The new handle of a bot. Yours is in your account
    pub handle: Option<String>,
    /// The new status, such as At the workshop. "" takes it away
    pub status: Option<String>,
    /// The new picture: the id of a PNG, JPEG, GIF or WebP that you uploaded, 2 MB at most
    #[schemars(extend("format" = "upload"))]
    pub avatar_id: Option<i64>,
    /// Take the picture away
    #[serde(default)]
    pub remove_avatar: bool,
    /// What to hear of in channels without a level of their own
    pub notify: Option<Notify>,
    /// The bot to change [default: you]
    pub user: Option<UserRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRole {
    /// A person: the handle, or the id
    pub user: UserRef,
    /// What they are from now on
    pub role: Role,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBot {
    /// What people type after @ to mention the bot
    pub handle: String,
    /// The name above its messages
    pub name: String,
}

/// Who can read a new channel: everyone, or only the people in it.
// `Serialize` puts the default into the schema.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NewChannelKind {
    #[default]
    Public,
    Private,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateChannel {
    /// The name: letters, numbers, dashes and underscores
    pub name: String,
    /// Who can find and read it: everyone, or only the people in it
    #[serde(default)]
    pub kind: NewChannelKind,
    /// What the channel is for
    #[serde(default)]
    pub topic: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListChannels {
    /// Include the archived ones
    #[serde(default)]
    pub include_archived: bool,
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

/// For what needs nothing but the channel, and cannot be done to a direct message.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneChannel {
    /// A channel: its name, or its id
    pub channel: ChannelRef,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeaveChannel {
    /// A channel: its name, or its id
    pub channel: ChannelRef,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchiveChannel {
    /// A channel: its name, or its id
    pub channel: ChannelRef,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

/// The same for what can be done to a direct message too.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneChat {
    /// A channel: its name, or its id. Or a person: @tom
    pub channel: ChannelRef,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateChannel {
    /// A channel: its name, or its id
    pub channel: ChannelRef,
    /// The new name
    pub name: Option<String>,
    /// The new topic. "" takes it away
    pub topic: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListMembers {
    /// A channel: its name, or its id. Or a person: @tom
    pub channel: ChannelRef,
    /// How many at once
    #[serde(default = "page")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: u32,
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

/// Somebody in a channel, or somebody who will be.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneMember {
    /// A channel: its name, or its id
    pub channel: ChannelRef,
    /// A person or a bot: the handle, or the id
    pub user: UserRef,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenDm {
    /// The people and bots: handles or ids, up to 7 beside you. Only yourself gives your notes
    pub users: Vec<UserRef>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendMessage {
    /// A channel: its name, or its id. Or a person: @tom
    pub channel: ChannelRef,
    /// What it says, in Markdown. It may be left out when there are files
    #[serde(default)]
    pub text: String,
    /// Answer this message, in its thread
    pub thread_id: Option<i64>,
    /// A file that you uploaded and have not sent yet: its id. Up to 10, in this order
    #[serde(default)]
    #[schemars(extend("format" = "upload"))]
    pub file_ids: Vec<i64>,
    /// A text of your own, up to 64 characters, new for each message. A second try with the same one sends nothing new
    pub nonce: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneFile {
    /// The file: its id
    pub file_id: i64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadFile {
    /// What to call the file
    pub name: String,
    /// The file itself in base64, at most 180 KB of it
    pub content: Option<String>,
    /// Its type, such as image/png. The file itself decides first
    pub r#type: Option<String>,
    /// The size of a picture in pixels, so that it gets its place before it is there
    #[schemars(range(min = 1, max = 65535))]
    pub width: Option<u16>,
    /// The size of a picture in pixels, so that it gets its place before it is there
    #[schemars(range(min = 1, max = 65535))]
    pub height: Option<u16>,
}

/// Either the file, or where to send it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileUpload {
    /// When it was in the call.
    pub file: Option<File>,
    /// Else: takes the bytes of the file as the body of a `POST`, once, and asks for no key. It answers with the `File`.
    #[schemars(extend("format" = "secret"))]
    pub upload_url: Option<String>,
    /// When `upload_url` ends.
    pub expires_at: Option<Time>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DownloadFile {
    /// The file: its id
    pub file_id: i64,
    /// Put the file in the answer too: a picture of at most 1 MB, or 40,000 characters of anything else
    #[serde(default)]
    pub inline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileDownload {
    /// What moot knows of it.
    pub file: File,
    /// Gives the bytes of the file, and asks for no key.
    #[schemars(extend("format" = "secret"))]
    pub download_url: String,
    /// When `download_url` ends.
    pub expires_at: Time,
    /// The file itself, when `inline` asked for it. Over MCP it stands beside this and not in it.
    pub content: Option<String>,
    /// Whether `content` is base64, and not the text itself.
    pub content_is_base64: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteFile {
    /// The file: its id
    pub file_id: i64,
    /// Only when it was not sent yet
    #[serde(default)]
    pub only_unsent: bool,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

/// How many messages are read when nobody says so.
fn fifty() -> u32 {
    50
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListMessages {
    /// A channel: its name, or its id. Or a person: @tom
    pub channel: ChannelRef,
    /// Only this message and the replies to it
    pub thread_id: Option<i64>,
    /// The ones just before this message
    pub before: Option<i64>,
    /// The ones just after this message
    pub after: Option<i64>,
    /// This message, with some before and after it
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
    /// What to look for. Put words that stand together between double quotes
    pub query: String,
    /// Only in this channel, or with this person: @tom
    pub channel: Option<ChannelRef>,
    /// Only from this person or bot
    pub author: Option<UserRef>,
    /// Only what was sent from then on: 2026-03-12, 3d or 12h
    pub from: Option<When>,
    /// Only what was sent before then: 2026-03-12, 3d or 12h
    pub to: Option<When>,
    /// How many at once
    #[serde(default = "twenty")]
    #[schemars(range(min = 1, max = 100))]
    pub limit: u32,
    /// Where to go on: the next_cursor of the answer before
    pub cursor: Option<String>,
}

/// A place in a channel: everything up to it has been read.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRead {
    /// A channel: its name, or its id. Or a person: @tom
    pub channel: ChannelRef,
    /// The last message that you have read [default: the newest]
    pub message_id: Option<i64>,
}

/// What you want to hear of a channel.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetNotify {
    /// A channel: its name, or its id. Or a person: @tom
    pub channel: ChannelRef,
    /// What to hear of
    pub notify: Level,
}

/// How many events are read when nobody says so.
fn hundred() -> u32 {
    100
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListEvents {
    /// The seq of the answer before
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
    /// The message: its id
    pub message_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteMessage {
    /// The message: its id
    pub message_id: i64,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditMessage {
    /// The message: its id
    pub message_id: i64,
    /// The new text, in Markdown
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReactToMessage {
    /// The message: its id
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
    /// In base64url: the `applicationServerKey`.
    pub key: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeepPush {
    /// Where the push service takes them, from the browser's subscription
    pub endpoint: String,
    /// The browser's public key, in base64url
    pub p256dh: String,
    /// The secret that goes with it, in base64url
    pub auth: String,
    /// What stands behind # in the link to say yes, when it is for that
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribePush {
    /// Only the browser with this address for notifications [default: all of yours]
    pub endpoint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeInvite {
    /// The invite: its id
    pub invite_id: i64,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

/// For what needs nothing but the invite link.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InviteLink {
    /// The whole link that you got. Put it between quotes
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartInvite {
    /// What stands behind # in the invite link
    pub token: String,
    /// Your name
    pub name: String,
    /// What people type after @ to mention you
    pub handle: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateToken {
    /// What it is for, such as laptop
    pub name: String,
    /// The bot that it is for. Only admins can [default: you]
    pub user: Option<UserRef>,
    /// read: only look. write: also what a member writes. manage: all that you may do yourself
    #[serde(default)]
    pub may: May,
    /// For manage: for how many days. After that it can still write
    #[schemars(range(min = 1, max = 90), extend("default" = 7))]
    pub manage_days: Option<u32>,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAccountToken {
    /// What it is for, such as laptop
    pub name: String,
    /// read: only look. write: also change your own things. manage: all that you may do yourself
    #[serde(default)]
    pub may: May,
    /// For manage: for how many days. After that it can still write
    #[schemars(range(min = 1, max = 90), extend("default" = 7))]
    pub manage_days: Option<u32>,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeAccountToken {
    /// The token: its id [default: the one that you use now]
    pub token_id: Option<i64>,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListTokens {
    /// A bot, to see its tokens. Only admins can [default: you]
    pub user: Option<UserRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeToken {
    /// The token: its id [default: the one that you use now]
    pub token_id: Option<i64>,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWebhook {
    /// Which way the messages go
    pub kind: WebhookKind,
    /// The name above its messages. An outgoing one is called after its host without it
    pub name: Option<String>,
    /// For incoming: the channel that it posts in
    pub channel: Option<ChannelRef>,
    /// For outgoing: the address to send to
    pub url: Option<String>,
    /// Who asked and has a link already: the question of that answer
    pub question: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteWebhook {
    /// The webhook: its id
    pub webhook_id: i64,
    /// Yes, do it. Without it the answer says what would happen, and nothing does
    #[serde(default)]
    pub sure: bool,
}
