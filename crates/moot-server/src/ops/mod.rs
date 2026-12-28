//! What the operations do. One private module per noun: the compiler then names a row without a handler, and a handler
//! without a row.

mod account;
mod allow;
mod auth;
mod channel;
mod client;
pub(crate) mod diagnostics;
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

use std::pin::Pin;

use moot_api::{
    Account, AccountShown, AccountToken, Action, AllowDone, AllowShown, AnswerAllow, ApiError, ArchiveChannel,
    AskProvider, Boot, Channel, CreateAccountToken, CreateBot, CreateChannel, CreateInvite, CreatePasskey, CreateToken,
    CreateWebhook, CreateWorkspace, DeactivateUser, DeleteFile, DeleteMessage, DeletePasskey, DeleteWebhook,
    DeleteWorkspace, Done, DownloadFile, EditMessage, ErrorCode, EventPage, File, FileDownload, FileUpload, Finish,
    FinishPasskey, Invite, InviteLink, InviteShown, KeepPasskey, KeepPush, LeaveChannel, Limit, List, ListAccounts,
    ListActions, ListChannels, ListEvents, ListMembers, ListMessages, ListProblems, ListTokens, ListUsers, LogLevels,
    MakeSignInLink, MarkRead, May, Me, Member, Membership, Message, MessagePage, MyWorkspace, NewAccountToken,
    NewInvite, NewToken, NewWebhook, Nothing, OPS, OneChannel, OneChat, OneFile, OneMember, OneMessage, OneUser,
    OnlyQuestion, OpenDm, Passkey, PickDemoPerson, Problem, PushKey, ReactToMessage, ReportFailure, RestoreWorkspace,
    RevokeAccountToken, RevokeInvite, RevokeSession, RevokeToken, Right, Role, STEPS, Scope, SearchMessages,
    SendMessage, ServerAccount, ServerCheck, ServerInfo, ServerWorkspace, Session, SetLog, SetNotify, SetPresence,
    SetRole, SetServerAdmin, SetupDone, ShowAllow, SignInLink, Start, StartInvite, StartSetup, ToProvider, Token,
    UnsubscribePush, UpdateAccount, UpdateChannel, UpdatePasskey, UpdateUser, UpdateWorkspace, UploadFile, UseProvider,
    UseSignInLink, User, UserKind, UserRef, Webhook, Who, Workspace,
};
use serde_json::Value;

use crate::auth::{Address, Asks, Browser, Caller, SignedIn, browsers_only, sign_in_first, touch, wrong_key};
use crate::log::{self, Request, via};
use crate::passkeys::{self, Site};
use crate::{App, Server, Shared, VERSION, store};
pub(crate) use allow::did;
pub(crate) use invite::let_in;
pub(crate) use message::send as send_message;
use question::Second;
pub(crate) use workspace::first_things;

/// What a handler knows of the request.
#[derive(Clone)]
pub struct Cx {
    pub asks: Asks,
    /// Where they are: see [`crate::auth::address`].
    pub address: Address,
    pub browser: Browser,
}

impl Cx {
    /// Who somebody is on the server.
    pub fn account(&self) -> Result<&SignedIn, ApiError> {
        let Asks { account, caller } = &self.asks;
        // A token of a workspace is somebody in it, and still not enough.
        account.as_ref().ok_or_else(|| if caller.is_some() { browsers_only() } else { sign_in_first() })
    }

    /// The address that was asked, when passkeys work there. For whatever signs somebody in.
    pub fn site(&self, server: &Shared) -> Result<&Site, ApiError> {
        self.browser.site.as_ref().ok_or_else(|| {
            let host = log::Host::of(self.browser.host.as_deref().unwrap_or_default());
            log::event::auth::wrong_address { host }.log();
            passkeys::elsewhere(server.sites())
        })
    }

    /// Who they are in this workspace.
    pub fn caller(&self) -> Result<&Caller, ApiError> {
        self.asks.caller()
    }

    fn actor(&self, op: &'static str, noting: moot_api::Noting) -> Result<store::Actor, ApiError> {
        let (by, token, server) = match &self.asks.caller {
            Some(user) => (user.id, user.token(), false),
            None => {
                let account = self.account()?;
                (account.id, account.token().map(|key| key.id), true)
            }
        };
        Ok(store::Actor { op, noting, by, token, asked_by: self.browser.for_token, server })
    }
}

type Answer<'a> = Pin<Box<dyn Future<Output = Result<Value, ApiError>> + Send + 'a>>;

/// What an operation runs in.
#[derive(Clone)]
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

/// The fields of an input, as the type of its row.
fn read<T: serde::de::DeserializeOwned>(input: Value) -> Result<T, ApiError> {
    serde_json::from_value(input).map_err(|_| invalid("moot cannot read this input."))
}

/// A row with `browser` has none: the page of Allow does it, with the steps of that row.
macro_rules! handler {
    ($scope:ident, browser, $($run:tt)*) => {
        None
    };
    (server, $right:ident, $($run:tt)*) => {
        Some(Handler::Server(handler!(@ $($run)*)))
    };
    (workspace, $right:ident, $($run:tt)*) => {
        Some(Handler::Workspace(handler!(@ $($run)*)))
    };
    (@ $noun:ident . $verb:ident, $in:ty => $out:ty $(, $note:ident)?) => {
        |place, cx, input| Box::pin(async move {
            let input: $in = read(input)?;
            let output: $out = $noun::$verb(place, cx, input $(, cx.actor(concat!(stringify!($noun), ".", stringify!($verb)), moot_api::noting!($note))?)?).await?;
            Ok(serde_json::to_value(output).map_err(crate::store::Error::from)?)
        })
    };
}

/// The second function of a row that destroys something, or that a person has to say yes to: what it would do. A row without one does not
/// compile.
macro_rules! second {
    ($scope:ident, $kind:ident, passkey, $($rest:tt)*) => {
        second!(@ $scope, $($rest)*)
    };
    ($scope:ident, $kind:ident, browser, $($rest:tt)*) => {
        second!(@ $scope, $($rest)*)
    };
    ($scope:ident, Destructive, $right:ident, $($rest:tt)*) => {
        second!(@ $scope, $($rest)*)
    };
    ($scope:ident, $kind:ident, $right:ident, $($rest:tt)*) => {
        None
    };
    (@ server, $($rest:tt)*) => {
        second!(@@ Server, $($rest)*)
    };
    (@ workspace, $($rest:tt)*) => {
        second!(@@ Workspace, $($rest)*)
    };
    (@@ $place:ident, $noun:ident . $verb:ident, $in:ty) => {
        Some(Second {
            asks: question::Asker::$place(|place, cx, input| {
                Box::pin(async move { $noun::asks::$verb(place, cx, read::<$in>(input)?).await })
            }),
            in_full: |input| Ok(serde_json::to_value(read::<$in>(input)?).map_err(crate::store::Error::from)?),
        })
    };
}

macro_rules! handlers {
    ($($scope:ident {$(
        $(#[doc = $text:literal])+
        $noun:ident . $verb:ident ($($positional:ident),*):
            $kind:ident, $who:ident, $right:ident, $again:ident, $in:ty => $out:ty $(, $note:ident)?;
    )*})*) => {
        /// In the order of `OPS`: both come from the one table.
        static HANDLERS: &[(Option<Handler>, Option<Second>)] = &[$($((
            handler!($scope, $right, $noun.$verb, $in => $out $(, $note)?),
            second!($scope, $kind, $right, $noun.$verb, $in),
        )),*),*];
    };
}
moot_api::operations!(handlers);

macro_rules! step_handlers {
    ($($scope:ident {$(
        #[doc = $text:literal]
        $noun:ident . $verb:ident: $who:ident, $in:ty => $out:ty, of $of:literal;
    )*})*) => {
        /// In the order of `STEPS`.
        static STEP_HANDLERS: &[Option<Handler>] = &[$($(handler!($scope, step, $noun.$verb, $in => $out)),*),*];
    };
}
moot_api::steps!(step_handlers);

/// An operation or a step, as far as running it goes.
#[derive(Clone, Copy)]
pub struct Row {
    pub id: &'static str,
    pub scope: Scope,
    pub who: Who,
    /// `None`: a step, whose handler says what it takes.
    right: Option<Right>,
    limit: Limit,
    /// The bucket for the calls that destroy or make something: `Op::limit_on_top`.
    on_top: Option<Limit>,
    /// The line that says what it does.
    action: &'static str,
    /// `None`: only a browser can do it.
    run: &'static Option<Handler>,
    second: Option<Second>,
}

impl Row {
    /// Whether a person has to say yes to it.
    fn needs_a_person(&self) -> bool {
        matches!(self.right, Some(Right::Passkey | Right::Browser))
    }
}

pub fn find(id: &str) -> Option<Row> {
    let op = OPS.iter().zip(HANDLERS).find(|(op, _)| op.id == id);
    let op = op.map(|(op, (run, second))| Row {
        id: op.id,
        scope: op.scope,
        who: op.who,
        right: Some(op.right),
        limit: op.limit(),
        on_top: op.limit_on_top(),
        action: op.summary(),
        run,
        second: *second,
    });
    op.or_else(|| {
        let (step, run) = STEPS.iter().zip(STEP_HANDLERS).find(|(step, _)| step.id == id)?;
        let (id, scope, who, action) = (step.id, step.scope, step.who, step.summary());
        Some(Row { id, scope, who, right: None, limit: step.limit(), on_top: None, action, run, second: None })
    })
}

/// What the lines of the log say of it.
fn request(place: &Place, cx: &Cx, op: &Row) -> Request {
    let (Asks { account, caller }, app) = (&cx.asks, place.parts().1);
    let account = account.as_ref().filter(|_| app.is_none()).map(|account| account.id);
    let user = caller.as_ref().map(|user| user.id);
    Request::for_app(op.id, via(cx.browser.how), app).by(user, account)
}

/// An error on its way to whoever asked, over HTTP or MCP: it gets the number of the request, and the log hears of it.
pub fn answered(e: ApiError) -> ApiError {
    log::refused(e.code.word(), e.field.as_deref().and_then(input::known));
    ApiError { request: log::number(), ..e }
}

/// Runs an operation or a step for whoever asks. HTTP and MCP both go through here.
pub async fn call(place: &Place, cx: &Cx, op: Row, input: Result<Value, ApiError>) -> Result<Value, ApiError> {
    log::within(request(place, cx, &op), checked(place, cx, op, input)).await
}

async fn checked(place: &Place, cx: &Cx, op: Row, input: Result<Value, ApiError>) -> Result<Value, ApiError> {
    let (shared, app) = place.parts();
    if (op.scope == Scope::Workspace) != app.is_some() {
        return Err(elsewhere(&op));
    }
    // Before anything else: what it says can be that this very token has ended.
    let answered = allow::answered(shared, app, cx, &op, input.as_ref().ok());
    // Nobody is behind the key that came along.
    let nobody = |e| match cx.browser.key() {
        Some(kind) if cx.asks.account.is_none() && cx.asks.caller.is_none() => wrong_key(shared, kind, cx.address, e),
        _ => e,
    };
    // Whether there is anybody at all comes before the limit; whether they are in here, and what they may do, after it.
    match op.who {
        _ if answered.is_some() => {}
        Who::Anyone => {}
        Who::Account | Who::ServerAdmin => {
            cx.account()
                .map_err(|e| if op.id == "invite.join" { invite::or_open_it(e, cx, input.as_ref().ok()) } else { e })
                .map_err(nobody)?;
        }
        Who::Member | Who::Admin if cx.asks.caller.is_none() => drop(cx.account().map_err(nobody)?),
        Who::Member | Who::Admin => {}
    }
    if shared.limits {
        shared.buckets.check(cx, op.limit)?;
    }
    if let (Some(app), Some(caller)) = (app, &cx.asks.caller) {
        app.used(caller);
    }
    if let Some(answer) = answered {
        return answer;
    }
    admit(cx, op.who)?;
    key_opens(cx, &op, input.as_ref().ok())?;
    // Only an object: serde would also fill the fields of a type from a list.
    let Value::Object(mut fields) = input? else { return Err(invalid("Send a JSON object.")) };
    // `null` and a field left out are the same, also for a field with a default.
    fields.retain(|_, value| !value.is_null());
    input::check(op.id, &mut fields)?;
    let output = async {
        if op.needs_a_person() {
            return allow::meant(place, cx, &op, fields).await;
        }
        // These two give an account one more way in, and are of a row that asks for the passkey.
        if ["passkey.start", "provider.start"].contains(&op.id) {
            crate::auth::fresh(shared, cx).await?;
        }
        let input = question::meant(place, cx, &op, fields).await?;
        run(place, cx, &op, input).await
    }
    .await;
    // After the handler: the cookie of a new session goes before that of the one they came with.
    touch(shared, app, cx).await;
    output.map_err(|e| match link_of(op.id) {
        Some(kind) if [ErrorCode::NotFound, ErrorCode::Gone].contains(&e.code) => {
            wrong_key(shared, kind, cx.address, e)
        }
        _ => e,
    })
}

/// Which link an operation or a step takes, when that is all that lets somebody do it.
fn link_of(op: &str) -> Option<&'static str> {
    match op {
        "invite.show" | "invite.join" | "invite.start" | "invite.finish" | "invite.use_provider" => Some("invite"),
        "auth.use_link" => Some("sign_in_link"),
        "setup.start" | "setup.finish" => Some("setup_link"),
        _ => None,
    }
}

/// The handler itself. Everything has been checked.
async fn run(place: &Place, cx: &Cx, op: &Row, input: Value) -> Result<Value, ApiError> {
    match (op.run, place) {
        (Some(Handler::Server(run)), Place::Server(server)) => run(server, cx, input).await,
        (Some(Handler::Workspace(run)), Place::Workspace(app)) => run(app, cx, input).await,
        _ => Err(elsewhere(op)),
    }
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

/// Whether what they came with may do this: contract.md, section 1, "What a token may do".
fn key_opens(cx: &Cx, op: &Row, input: Option<&Value>) -> Result<(), ApiError> {
    let of_the_server = cx.asks.account.as_ref().and_then(SignedIn::token);
    let of_a_workspace = cx.asks.caller.as_ref().and_then(|caller| Some((caller, caller.token()?)));
    let (may, mine, ends) = match (of_the_server, of_a_workspace) {
        // What a page of the server and its browser say to each other is nothing for a program.
        (Some(_), _) if op.right.is_none() => return Err(browsers_only()),
        (Some(key), _) => (key.may, key.id, "account.revoke_token"),
        (None, Some((caller, _))) if caller.is_bot && op.needs_a_person() => {
            return Err(ApiError::new(ErrorCode::Forbidden, "A bot cannot do this."));
        }
        (None, Some((caller, mine))) => (caller.may, mine, "token.revoke"),
        (None, None) => return Ok(()),
    };
    let least = match op.right {
        Some(Right::Read) => May::Read,
        // A step too: `presence.set` shows its person to others, and keeps their phone silent.
        None | Some(Right::Write) => May::Write,
        Some(Right::Manage | Right::Passkey | Right::Browser) => May::Manage,
    };
    // Every token may end itself, so signing out always works.
    let named = input.map(|input| &input["token_id"]);
    let ends_itself = op.id == ends && named.is_some_and(|id| id.is_null() || id.as_i64() == Some(mine));
    match (of_the_server, of_a_workspace) {
        _ if may >= least || ends_itself => Ok(()),
        (Some(key), _) => Err(key.may_not()),
        (None, Some((caller, _))) => Err(caller.token_may_not()),
        (None, None) => Ok(()),
    }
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
    use moot_api::Time;

    use super::*;
    use crate::auth::{Key, OpenSession, With};

    /// The request was admitted, but the demotion committed before its read transaction started.
    #[tokio::test]
    async fn list_actions_checks_again_when_it_reads() {
        let server = crate::demo::server(crate::Settings::default()).await.unwrap();
        let app = server.at("harbour-bikes");
        let now = server.clock.now();
        let mia = server.accounts.read(move |tx| store::session(tx, &[1; 32], now)).await.unwrap().unwrap();
        let caller = crate::auth::caller(&app, &mia).await.unwrap().unwrap();
        let (account, user) = (mia.id, caller.id);
        let cx = |caller| Cx {
            asks: Asks { account: Some(mia.clone()), caller },
            address: Address::here(),
            browser: Browser::default(),
        };
        let page = || ListActions { user: None, cursor: None, limit: 1 };
        let (here, there) = (cx(None), cx(Some(caller)));
        server::list_actions(&server, &here, page()).await.unwrap();
        workspace::list_actions(&app, &there, page()).await.unwrap();
        server.accounts.write(move |tx, _| store::set_server_admin(tx, account, false)).await.unwrap();
        app.store.write(move |tx, _| store::set_role(tx, user, Role::Member)).await.unwrap();
        assert_eq!(server::list_actions(&server, &here, page()).await.unwrap_err().code, ErrorCode::Forbidden);
        assert_eq!(workspace::list_actions(&app, &there, page()).await.unwrap_err().code, ErrorCode::Forbidden);
    }

    #[test]
    fn admit_asks_for_a_session_and_then_for_the_role() {
        let refusal = |account: Option<bool>, role: Option<Role>, who| {
            let account = account.map(|server_admin| SignedIn {
                id: 1,
                uid: [1; 16],
                server_admin,
                with: With::Session(OpenSession { id: 1, verified_at: Time(0), passkey: None }),
                used_at: Some(Time(0)),
                hash: [0; 32],
            });
            let caller = role.map(|role| Caller::new(1, 1, role, Key::Session(1), May::Manage, None));
            let asks = Asks { account, caller };
            let cx = Cx { asks, address: Address::here(), browser: Browser::default() };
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
