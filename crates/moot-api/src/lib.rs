//! What moot promises to every client: the operation table, its types, the events and the error codes. No I/O.

mod error;
mod event;
mod openapi;
mod ops;
mod types;

pub use error::{ApiError, ErrorBody, ErrorCode};
pub use event::{Event, EventBody};
pub use openapi::openapi;
pub use ops::{Kind, OPS, Op, Scope, Who};
pub use types::{
    Account, AccountShown, Boot, Channel, ChannelKind, ChannelRef, CreateChannel, CreateInvite, CreateWorkspace,
    DeleteFile, DemoPerson, EditMessage, File, Finish, FinishPasskey, Invite, InviteShown, JoinInvite, List,
    ListAccounts, ListChannels, ListMembers, ListMessages, ListUsers, MakeSignInLink, MarkRead, Me, Member, Membership,
    Message, MessagePage, MyWorkspace, NewChannelKind, NewInvite, Nothing, Notify, OneChannel, OneFile, OneMember,
    OneMessage, OneUser, OpenDm, Passkey, PickDemoPerson, Presence, PushKey, ReactToMessage, Reaction, RemovePasskey,
    RenamePasskey, RevokeInvite, RevokeSession, Role, SearchMessages, SendMessage, ServerAccount, ServerInfo,
    ServerWorkspace, Session, SetNotify, SetPresence, SetRole, SetServerAdmin, SetupDone, ShowInvite, SignInLink,
    Standing, Start, StartInvite, StartSetup, SubscribePush, ThreadState, Time, UnsubscribePush, UpdateAccount,
    UpdateChannel, UpdateUser, UpdateWorkspace, UseSignInLink, User, UserKind, UserRef, Workspace,
};
