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
    CreateInvite, CreateWorkspace, EditMessage, File, Invite, InviteShown, List, ListChannels, ListMembers,
    ListMessages, ListUsers, Login, MarkRead, Me, Member, Membership, Message, MessagePage, MyWorkspace,
    NewChannelKind, NewInvite, Nothing, Notify, OneChannel, OneMember, OneMessage, OpenDm, ReactToMessage, Reaction,
    RevokeInvite, Role, SendMessage, ServerInfo, ServerWorkspace, SetNotify, SetupDone, ShowInvite, ShowUser,
    ThreadState, Time, UpdateChannel, UpdateWorkspace, User, UserKind, UserRef, Workspace,
};
