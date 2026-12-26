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
    AcceptInvite, Account, AccountShown, Boot, Channel, ChannelKind, ChannelRef, CompleteSetup, CreateChannel,
    CreateInvite, CreateWorkspace, DemoPerson, EditMessage, File, Finish, FinishPasskey, Invite, InviteShown, List,
    ListChannels, ListMembers, ListMessages, ListUsers, Login, MakeSignInLink, MarkRead, Me, Member, Membership,
    Message, MessagePage, MyWorkspace, NewChannelKind, NewInvite, Nothing, Notify, OneChannel, OneMember, OneMessage,
    OpenDm, Passkey, PickDemoPerson, ReactToMessage, Reaction, RemovePasskey, RenamePasskey, RevokeInvite, Role,
    SendMessage, ServerInfo, SetNotify, SetupDone, ShowInvite, ShowUser, SignInLink, Start, StartInvite, StartSetup,
    ThreadState, Time, UpdateChannel, UpdateWorkspace, UseSignInLink, User, UserKind, UserRef, Workspace, a_passkey,
};
