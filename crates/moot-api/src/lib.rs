//! What moot promises to every client: the operation table, its types, the events and the error codes. No I/O.

mod error;
mod event;
mod openapi;
mod ops;
mod types;

pub use error::{ApiError, ErrorBody, ErrorCode};
pub use event::{Event, EventBody};
pub use openapi::openapi;
pub use ops::{Kind, OPS, Op, Who};
pub use types::{
    Boot, Channel, ChannelKind, ChannelRef, CompleteSetup, List, ListMembers, ListUsers, Login, Me, Member, Membership,
    Nothing, Notify, Role, ServerInfo, ShowUser, Time, UpdateWorkspace, User, UserKind, UserRef, Workspace,
};
