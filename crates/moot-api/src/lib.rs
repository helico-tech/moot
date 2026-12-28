//! What moot promises to every client: the operation table, its types, the events and the error codes. No I/O.

mod error;
mod event;
mod limits;
mod number;
mod openapi;
mod ops;
mod routes;
mod types;

pub use error::{About, ApiError, DID_NOT_WORK, DISK_FULL, ErrorBody, ErrorCode, Prove, number_to_tell};
pub use event::{Event, EventBody, EventPage, OtherEvent};
pub use limits::Limit;
pub use number::Number;
pub use openapi::{PROMISE, openapi};
pub use ops::{Again, Kind, NOUNS, Noting, Noun, OPS, Op, Right, STEPS, Scope, Step, Title, Who};
pub use routes::{Close, ROUTES, Route};
pub use types::{
    Account, AccountShown, AccountToken, Action, AllowDone, AllowOutcome, AllowShown, AnswerAllow, ArchiveChannel,
    AskProvider, AskedHow, AskedWith, Boot, Channel, ChannelKind, ChannelRef, CreateAccountToken, CreateBot,
    CreateChannel, CreateInvite, CreatePasskey, CreateToken, CreateWebhook, CreateWorkspace, DeactivateUser,
    DeleteFile, DeleteMessage, DeletePasskey, DeleteWebhook, DeleteWorkspace, Delivered, DemoPerson, DiskCheck, Done,
    DownloadFile, EditMessage, File, FileDownload, FileUpload, Finish, FinishPasskey, Invite, InviteLink, InviteShown,
    KeepPasskey, KeepPush, LeaveChannel, Level, LinkMade, List, ListAccounts, ListActions, ListChannels, ListEvents,
    ListMembers, ListMessages, ListProblems, ListTokens, ListUsers, LogLevels, MakeSignInLink, MarkRead, May, Me,
    Member, Membership, Message, MessagePage, MyWorkspace, NewAccountToken, NewChannelKind, NewInvite, NewToken,
    NewWebhook, Nothing, Notify, OneChannel, OneChat, OneFile, OneMember, OneMessage, OneUser, OnlyQuestion, OpenDm,
    Passkey, PickDemoPerson, Presence, Problem, ProviderCheck, PushCheck, PushKey, PushSkipped, ReactToMessage,
    Reaction, ReportFailure, RestoreWorkspace, RevokeAccountToken, RevokeInvite, RevokeSession, RevokeToken, Role,
    SearchMessages, SendMessage, SentFrom, ServerAccount, ServerCheck, ServerInfo, ServerSettings, ServerWorkspace,
    Session, SetLog, SetNotify, SetPresence, SetRole, SetServerAdmin, SettingSource, SetupDone, ShowAllow, SignInLink,
    Standing, Start, StartInvite, StartSetup, ThreadState, Time, ToProvider, Token, UnsubscribePush, UpdateAccount,
    UpdateChannel, UpdatePasskey, UpdateUser, UpdateWorkspace, UploadFile, UseProvider, UseSignInLink, User, UserKind,
    UserRef, Webhook, WebhookCheck, WebhookKind, When, Workspace, WorkspaceCheck, Wrong,
};
