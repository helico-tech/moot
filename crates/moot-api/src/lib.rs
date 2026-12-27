//! What moot promises to every client: the operation table, its types, the events and the error codes. No I/O.

mod error;
mod event;
mod openapi;
mod ops;
mod types;

pub use error::{ApiError, ErrorBody, ErrorCode};
pub use event::{Event, EventBody, EventPage};
pub use openapi::openapi;
pub use ops::{Kind, OPS, Op, Scope, Who};
pub use types::{
    Account, AccountShown, Boot, Channel, ChannelKind, ChannelRef, CreateBot, CreateChannel, CreateInvite, CreateToken,
    CreateWebhook, CreateWorkspace, DeleteWebhook, DemoPerson, EditMessage, File, Finish, FinishPasskey, Invite,
    InviteShown, JoinInvite, List, ListAccounts, ListChannels, ListEvents, ListMembers, ListMessages, ListTokens,
    ListUsers, MakeSignInLink, MarkRead, Me, Member, Membership, Message, MessagePage, MyWorkspace, NewChannelKind,
    NewInvite, NewToken, NewWebhook, Nothing, Notify, OneChannel, OneMember, OneMessage, OpenDm, Passkey,
    PickDemoPerson, ReactToMessage, Reaction, RemovePasskey, RenamePasskey, RevokeInvite, RevokeSession, RevokeToken,
    Role, SendMessage, ServerAccount, ServerInfo, ServerWorkspace, Session, SetNotify, SetServerAdmin, SetupDone,
    ShowInvite, ShowUser, SignInLink, Standing, Start, StartInvite, StartSetup, ThreadState, Time, Token,
    UpdateAccount, UpdateChannel, UpdateWorkspace, UseSignInLink, User, UserKind, UserRef, Webhook, WebhookKind,
    Workspace,
};
