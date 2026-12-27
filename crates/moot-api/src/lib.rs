//! What moot promises to every client: the operation table, its types, the events and the error codes. No I/O.

mod error;
mod event;
mod openapi;
mod ops;
mod types;

pub use error::{About, ApiError, ErrorBody, ErrorCode, Prove};
pub use event::{Event, EventBody, EventPage, OtherEvent};
pub use openapi::openapi;
pub use ops::{Kind, OPS, Op, Scope, Who};
pub use types::{
    Account, AccountShown, Boot, Channel, ChannelKind, ChannelRef, CreateBot, CreateChannel, CreateInvite, CreateToken,
    CreateWebhook, CreateWorkspace, DeleteFile, DeletePasskey, DeleteWebhook, DemoPerson, Done, EditMessage, File,
    Finish, FinishPasskey, Invite, InviteShown, JoinInvite, Level, List, ListAccounts, ListChannels, ListEvents,
    ListMembers, ListMessages, ListTokens, ListUsers, MakeSignInLink, MarkRead, Me, Member, Membership, Message,
    MessagePage, MyWorkspace, NewChannelKind, NewInvite, NewToken, NewWebhook, Nothing, Notify, OneChannel, OneFile,
    OneMember, OneMessage, OneUser, OpenDm, Passkey, PickDemoPerson, Presence, PushKey, ReactToMessage, Reaction,
    RevokeInvite, RevokeSession, RevokeToken, Role, SearchMessages, SendMessage, ServerAccount, ServerInfo,
    ServerWorkspace, Session, SetNotify, SetPresence, SetRole, SetServerAdmin, SetupDone, ShowInvite, SignInLink,
    Standing, Start, StartInvite, StartSetup, SubscribePush, ThreadState, Time, ToProvider, Token, UnsubscribePush,
    UpdateAccount, UpdateChannel, UpdatePasskey, UpdateUser, UpdateWorkspace, UseProvider, UseSignInLink, User,
    UserKind, UserRef, Webhook, WebhookKind, Workspace,
};
