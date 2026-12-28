//! What moot promises to every client: the operation table, its types, the events and the error codes. No I/O.

mod error;
mod event;
mod limits;
mod openapi;
mod ops;
mod routes;
mod types;

pub use error::{About, ApiError, ErrorBody, ErrorCode, Prove};
pub use event::{Event, EventBody, EventPage, OtherEvent};
pub use limits::Limit;
pub use openapi::{PROMISE, openapi};
pub use ops::{Again, Kind, NOUNS, Noun, OPS, Op, Right, STEPS, Scope, Step, Title, Who};
pub use routes::{Close, ROUTES, Route};
pub use types::{
    Account, AccountShown, AccountToken, AllowDone, AllowOutcome, AllowShown, AnswerAllow, ArchiveChannel, AskProvider,
    AskedHow, AskedWith, Boot, Channel, ChannelKind, ChannelRef, CreateAccountToken, CreateBot, CreateChannel,
    CreateInvite, CreatePasskey, CreateToken, CreateWebhook, CreateWorkspace, DeactivateUser, DeleteFile,
    DeleteMessage, DeletePasskey, DeleteWebhook, DeleteWorkspace, Delivered, DemoPerson, Done, DownloadFile,
    EditMessage, File, FileDownload, FileUpload, Finish, FinishPasskey, Invite, InviteLink, InviteShown, KeepPasskey,
    KeepPush, LeaveChannel, Level, List, ListAccounts, ListChannels, ListEvents, ListMembers, ListMessages, ListTokens,
    ListUsers, MakeSignInLink, MarkRead, May, Me, Member, Membership, Message, MessagePage, MyWorkspace,
    NewAccountToken, NewChannelKind, NewInvite, NewToken, NewWebhook, Nothing, Notify, OneChannel, OneChat, OneFile,
    OneMember, OneMessage, OneUser, OnlyQuestion, OpenDm, Passkey, PickDemoPerson, Presence, PushKey, ReactToMessage,
    Reaction, RestoreWorkspace, RevokeAccountToken, RevokeInvite, RevokeSession, RevokeToken, Role, SearchMessages,
    SendMessage, SentFrom, ServerAccount, ServerInfo, ServerWorkspace, Session, SetNotify, SetPresence, SetRole,
    SetServerAdmin, SetupDone, ShowAllow, SignInLink, Standing, Start, StartInvite, StartSetup, ThreadState, Time,
    ToProvider, Token, UnsubscribePush, UpdateAccount, UpdateChannel, UpdatePasskey, UpdateUser, UpdateWorkspace,
    UploadFile, UseProvider, UseSignInLink, User, UserKind, UserRef, Webhook, WebhookKind, When, Workspace,
};
