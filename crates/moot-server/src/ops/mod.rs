//! What the operations do. One private module per noun: the compiler then names a row without a handler, and a handler
//! without a row.

mod account;
mod auth;
mod channel;
mod client;
mod dm;
mod event;
pub(crate) mod file;
mod input;
mod invite;
mod message;
mod passkey;
mod presence;
mod provider;
mod push;
mod question;
mod server;
mod setup;
mod token;
mod typing;
mod user;
mod webhook;
mod workspace;

use std::net::IpAddr;
use std::pin::Pin;

use moot_api::{
    Account, AccountShown, ApiError, ArchiveChannel, Boot, Channel, CreateBot, CreateChannel, CreateInvite,
    CreatePasskey, CreateToken, CreateWebhook, CreateWorkspace, DeactivateUser, DeleteFile, DeleteMessage,
    DeletePasskey, DeleteWebhook, Done, DownloadFile, EditMessage, ErrorCode, EventPage, File, FileDownload,
    FileUpload, Finish, FinishPasskey, Invite, InviteLink, InviteShown, KeepPush, LeaveChannel, List, ListAccounts,
    ListChannels, ListEvents, ListMembers, ListMessages, ListTokens, ListUsers, MakeSignInLink, MarkRead, May, Me,
    Member, Membership, Message, MessagePage, MyWorkspace, NewInvite, NewToken, NewWebhook, Nothing, OPS, OneChannel,
    OneChat, OneFile, OneMember, OneMessage, OneUser, OpenDm, Passkey, PickDemoPerson, PushKey, ReactToMessage,
    RevokeInvite, RevokeSession, RevokeToken, Right, Role, STEPS, Scope, SearchMessages, SendMessage, ServerAccount,
    ServerInfo, ServerWorkspace, Session, SetNotify, SetPresence, SetRole, SetServerAdmin, SetupDone, SignInLink,
    Start, StartInvite, StartSetup, ToProvider, Token, UnsubscribePush, UpdateAccount, UpdateChannel, UpdatePasskey,
    UpdateUser, UpdateWorkspace, UploadFile, UseProvider, UseSignInLink, User, UserKind, UserRef, Webhook, Who,
    Workspace,
};
use serde_json::Value;

use crate::auth::{Asks, Browser, Caller, SignedIn, sign_in_first, touch};
use crate::passkeys::{self, Site};
use crate::{App, Server, Shared, VERSION, log, store};
pub(crate) use invite::let_in;
pub(crate) use message::send as send_message;
use question::Asker;
pub(crate) use workspace::first_things;

/// What a handler knows of the request.
pub struct Cx {
    pub asks: Asks,
    /// Where they are: see [`crate::auth::address`].
    pub address: IpAddr,
    pub browser: Browser,
}

impl Cx {
    /// Who is signed in on the server.
    pub fn account(&self) -> Result<&SignedIn, ApiError> {
        let Asks { account, caller } = &self.asks;
        // To the server a token is nobody. In a workspace it is somebody, and still not enough.
        account.as_ref().ok_or_else(|| if caller.is_some() { browsers_only() } else { sign_in_first() })
    }

    /// The address that was asked, when passkeys work there. For whatever signs somebody in.
    pub fn site(&self, server: &Shared) -> Result<&Site, ApiError> {
        self.browser.site.as_ref().ok_or_else(|| passkeys::elsewhere(server.sites()))
    }

    /// Who they are in this workspace.
    pub fn caller(&self) -> Result<&Caller, ApiError> {
        self.asks.caller()
    }

    /// For what only a browser can do: where in the web app one does it. `path` starts with `/`.
    fn in_the_web_app(&self, path: &str) -> ApiError {
        let address = self.browser.address.as_deref().unwrap_or_default();
        ApiError::new(ErrorCode::Forbidden, format!("Do this in the web app: {address}{path}"))
    }
}

type Answer<'a> = Pin<Box<dyn Future<Output = Result<Value, ApiError>> + Send + 'a>>;

/// What an operation runs in.
pub enum Place {
    Server(Server),
    Workspace(App),
}

impl Place {
    /// What all places have, and the workspace when it is one.
    pub fn parts(&self) -> (&Shared, Option<&App>) {
        match self {
            Self::Server(server) => (server, None),
            Self::Workspace(app) => (app, Some(app)),
        }
    }
}

pub enum Handler {
    Server(for<'a> fn(&'a Server, &'a Cx, Value) -> Answer<'a>),
    Workspace(for<'a> fn(&'a App, &'a Cx, Value) -> Answer<'a>),
}

macro_rules! handler {
    (server, $($run:tt)*) => {
        Handler::Server(handler!(@ $($run)*))
    };
    (workspace, $($run:tt)*) => {
        Handler::Workspace(handler!(@ $($run)*))
    };
    (@ $noun:ident . $verb:ident, $in:ty => $out:ty) => {
        |place, cx, input| Box::pin(async move {
            let input: $in = serde_json::from_value(input).map_err(|_| invalid("moot cannot read this input."))?;
            let output: $out = $noun::$verb(place, cx, input).await?;
            Ok(serde_json::to_value(output).map_err(crate::store::Error::from)?)
        })
    };
}

/// The second function of a row that destroys something: what it would hit. A row without one does not compile. Those with `passkey`
/// get theirs with M5-17, and none of the server has `sure` yet.
macro_rules! asks {
    ($scope:ident, Destructive, passkey, $($rest:tt)*) => {
        None
    };
    (workspace, Destructive, $right:ident, $noun:ident . $verb:ident, $in:ty) => {
        Some(|app, cx, input| {
            Box::pin(async move {
                let input: $in = serde_json::from_value(input).map_err(|_| invalid("moot cannot read this input."))?;
                $noun::asks::$verb(app, cx, input).await
            })
        })
    };
    ($scope:ident, Query, $($rest:tt)*) => {
        None
    };
    ($scope:ident, Edit, $($rest:tt)*) => {
        None
    };
    ($scope:ident, Overwrite, $($rest:tt)*) => {
        None
    };
}

macro_rules! handlers {
    ($($scope:ident {$(
        $(#[doc = $text:literal])+
        $noun:ident . $verb:ident ($($positional:ident),*):
            $kind:ident, $who:ident, $right:ident, $again:ident, $in:ty => $out:ty;
    )*})*) => {
        /// In the order of `OPS`: both come from the one table.
        static HANDLERS: &[(Handler, Option<Asker>)] =
            &[$($((handler!($scope, $noun.$verb, $in => $out), asks!($scope, $kind, $right, $noun.$verb, $in))),*),*];
    };
}
moot_api::operations!(handlers);

macro_rules! step_handlers {
    ($($scope:ident {$(
        #[doc = $text:literal]
        $noun:ident . $verb:ident: $who:ident, $in:ty => $out:ty, of $of:literal;
    )*})*) => {
        /// In the order of `STEPS`.
        static STEP_HANDLERS: &[Handler] = &[$($(handler!($scope, $noun.$verb, $in => $out)),*),*];
    };
}
moot_api::steps!(step_handlers);

/// An operation or a step, as far as running it goes.
#[derive(Clone, Copy)]
pub struct Row {
    id: &'static str,
    pub scope: Scope,
    pub who: Who,
    /// `None`: a step, whose handler says what it takes.
    right: Option<Right>,
    /// The line that says what it does.
    action: &'static str,
    run: &'static Handler,
    asks: Option<Asker>,
}

pub fn find(id: &str) -> Option<Row> {
    let op = OPS.iter().zip(HANDLERS).find(|(op, _)| op.id == id);
    let op = op.map(|(op, (run, asks))| Row {
        id: op.id,
        scope: op.scope,
        who: op.who,
        right: Some(op.right),
        action: op.summary(),
        run,
        asks: *asks,
    });
    op.or_else(|| {
        let (step, run) = STEPS.iter().zip(STEP_HANDLERS).find(|(step, _)| step.id == id)?;
        let (id, scope, who, action) = (step.id, step.scope, step.who, step.summary());
        Some(Row { id, scope, who, right: None, action, run, asks: None })
    })
}

/// Runs an operation or a step for whoever asks. HTTP and MCP both go through here.
pub async fn call(place: &Place, cx: &Cx, op: Row, input: Result<Value, ApiError>) -> Result<Value, ApiError> {
    let (shared, app) = place.parts();
    if (op.scope == Scope::Workspace) != app.is_some() {
        return Err(elsewhere(&op));
    }
    // Whether there is anybody at all comes before the limit; whether they are in here, and what they may do, after it.
    match op.who {
        Who::Anyone => {}
        Who::Account | Who::ServerAdmin => drop(cx.account()?),
        Who::Member | Who::Admin if cx.asks.caller.is_none() => drop(cx.account()?),
        Who::Member | Who::Admin => {}
    }
    if shared.limits {
        shared.buckets.check(cx, op.id)?;
    }
    admit(cx, op.who)?;
    key_opens(cx, &op, input.as_ref().ok())?;
    // Only an object: serde would also fill the fields of a type from a list.
    let Value::Object(mut fields) = input? else { return Err(invalid("Send a JSON object.")) };
    // `null` and a field left out are the same, also for a field with a default.
    fields.retain(|_, value| !value.is_null());
    input::check(op.id, &mut fields)?;
    let output = match (op.run, place) {
        (Handler::Server(run), Place::Server(server)) => run(server, cx, Value::Object(fields)).await,
        (Handler::Workspace(run), Place::Workspace(app)) => match question::meant(app, cx, &op, fields).await {
            Ok((input, asked)) => {
                let line = question::line(app, cx, &op, asked, &input).await;
                let output = run(app, cx, input).await;
                if let (Ok(_), Some(line)) = (&output, line) {
                    log(line);
                }
                output
            }
            Err(e) => Err(e),
        },
        _ => Err(elsewhere(&op)),
    };
    // After the handler: the cookie of a new session goes before that of the one they came with.
    touch(shared, app, cx).await;
    output
}

/// For one that this server does not have. The same in every workspace, also in one that is not there.
pub fn no_operation(id: &str) -> ApiError {
    let text = format!("This moot ({VERSION}) has no {id}. It may be older than your program.");
    ApiError::new(ErrorCode::NoOperation, text)
}

/// It is there, but not for another method than POST.
pub fn not_with_post(op: &Row) -> ApiError {
    ApiError::new(ErrorCode::NoOperation, format!("Call {} with POST. This is moot {VERSION}.", op.id))
}

/// It is there, but not where it was asked for.
pub fn elsewhere(op: &Row) -> ApiError {
    let id = op.id;
    let text = match op.scope {
        Scope::Server => format!("{id} belongs to the server: POST /api/v1/{id}. This is moot {VERSION}."),
        Scope::Workspace => {
            format!("{id} belongs to a workspace: POST /<workspace>/api/v1/{id}. This is moot {VERSION}.")
        }
    };
    ApiError::new(ErrorCode::NoOperation, text)
}

fn browsers_only() -> ApiError {
    ApiError::new(ErrorCode::Forbidden, "Sign in with a browser to do this.")
}

const ADMINS: &str = "Only an admin can do this.";

fn admit(cx: &Cx, who: Who) -> Result<(), ApiError> {
    let forbidden = |text| Err(ApiError::new(ErrorCode::Forbidden, text));
    match who {
        Who::Anyone => Ok(()),
        Who::Account => cx.account().map(drop),
        Who::ServerAdmin if !cx.account()?.server_admin => forbidden("Only a server admin can do this."),
        Who::ServerAdmin => Ok(()),
        Who::Member => cx.caller().map(drop),
        // The person: whether their key may do it comes after that.
        Who::Admin if cx.caller()?.person == Role::Member => forbidden(ADMINS),
        Who::Admin => Ok(()),
    }
}

/// Fails for a bot.
async fn people_only(app: &App, user: i64) -> Result<(), ApiError> {
    let user = app.store.read(move |tx| store::user(tx, &UserRef::Id(user))).await?;
    if user.kind == UserKind::Bot {
        return Err(ApiError::new(ErrorCode::Forbidden, "Only a person can do this."));
    }
    Ok(())
}

/// Whether what they came with may do this: contract.md, section 1, "What a token may do". No person can say yes for a token yet (M5-17).
fn key_opens(cx: &Cx, op: &Row, input: Option<&Value>) -> Result<(), ApiError> {
    let Some((caller, mine)) = cx.asks.caller.as_ref().and_then(|caller| Some((caller, caller.token()?))) else {
        return Ok(());
    };
    let least = match op.right {
        Some(Right::Read) => May::Read,
        // A step too: `presence.set` shows its person to others, and keeps their phone silent.
        None | Some(Right::Write) => May::Write,
        Some(Right::Manage | Right::Passkey) => May::Manage,
        // The handler says to everybody where it goes.
        Some(Right::Browser) => May::Read,
    };
    // Every token may end itself, so signing out always works.
    let named = input.map(|input| &input["token_id"]);
    let ends_itself = op.id == "token.revoke" && named.is_some_and(|id| id.is_null() || id.as_i64() == Some(mine));
    if caller.may < least && !ends_itself {
        return Err(caller.token_may_not());
    }
    if op.right == Some(Right::Passkey) { Err(browsers_only()) } else { Ok(()) }
}

pub fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Invalid, message)
}

/// Which page of a list is asked for: contract.md, section 1, "Lists". A list is in the order of its ids, so its cursor is the
/// last id of the page before.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Page {
    after: i64,
    limit: u32,
}

impl Page {
    /// `limit`: the type of the input says how few and how many.
    fn of(limit: u32, cursor: Option<&str>) -> Result<Self, ApiError> {
        let after = cursor.map_or(Ok(0), |cursor| {
            let id = cursor.parse().ok().filter(|id| *id > 0);
            id.ok_or_else(|| invalid("That cursor doesn’t work. Leave it out to start over.").at("cursor"))
        });
        Ok(Self { after: after?, limit })
    }

    /// How many to read: one more than the page has, to see whether there is another page.
    fn most(self) -> u32 {
        self.limit + 1
    }

    /// The answer, from what was read.
    fn list<T>(self, mut items: Vec<T>, id: impl Fn(&T) -> i64) -> List<T> {
        let truncated = items.len() > self.limit as usize;
        items.truncate(self.limit as usize);
        let next_cursor = items.last().filter(|_| truncated).map(|last| id(last).to_string());
        List { count: items.len() as u32, limit: self.limit, truncated, next_cursor, items }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use moot_api::Time;

    use super::*;
    use crate::auth::Key;

    #[test]
    fn admit_asks_for_a_session_and_then_for_the_role() {
        let refusal = |account: Option<bool>, role: Option<Role>, who| {
            let account = account.map(|server_admin| SignedIn {
                id: 1,
                uid: [1; 16],
                server_admin,
                session: 1,
                used_at: Time(0),
                verified_at: Time(0),
                passkey: None,
                hash: [0; 32],
            });
            let caller = role.map(|role| Caller::new(1, 1, role, Key::Session(1), May::Manage, None));
            let asks = Asks { account, caller };
            let cx = Cx { asks, address: Ipv4Addr::LOCALHOST.into(), browser: Browser::default() };
            admit(&cx, who).err().map(|e| e.code)
        };
        let (none, forbidden) = (Some(ErrorCode::Unauthorized), Some(ErrorCode::Forbidden));
        for (account, role, account_may, server_admin, member, admin) in [
            (None, None, none, none, none, none),
            // With a token.
            (None, Some(Role::Owner), forbidden, forbidden, None, None),
            (Some(false), None, None, forbidden, Some(ErrorCode::NotFound), Some(ErrorCode::NotFound)),
            (Some(true), None, None, None, Some(ErrorCode::NotFound), Some(ErrorCode::NotFound)),
            (Some(false), Some(Role::Member), None, forbidden, None, forbidden),
            (Some(false), Some(Role::Admin), None, forbidden, None, None),
            (Some(false), Some(Role::Owner), None, forbidden, None, None),
        ] {
            let got = [Who::Account, Who::ServerAdmin, Who::Member, Who::Admin].map(|who| refusal(account, role, who));
            assert_eq!(got, [account_may, server_admin, member, admin], "{account:?}, {role:?}");
            assert_eq!(refusal(account, role, Who::Anyone), None);
        }
    }
}
