//! What the operations do. One private module per noun: the compiler then names a row without a handler, and a handler
//! without a row.

mod auth;
mod channel;
mod client;
mod dm;
mod invite;
mod message;
mod server;
mod setup;
mod user;
mod workspace;

use std::net::IpAddr;
use std::pin::Pin;

use moot_api::{
    AcceptInvite, ApiError, Boot, Channel, CompleteSetup, CreateChannel, CreateInvite, EditMessage, ErrorCode, Invite,
    InviteShown, List, ListChannels, ListMembers, ListMessages, ListUsers, Login, MarkRead, Me, Member, Membership,
    Message, MessagePage, NewInvite, Nothing, OPS, OneChannel, OneMember, OneMessage, Op, OpenDm, ReactToMessage,
    RevokeInvite, Role, SendMessage, ServerInfo, SetNotify, ShowInvite, ShowUser, UpdateChannel, UpdateWorkspace, User,
    Who, Workspace,
};
use serde_json::Value;

use crate::App;
use crate::auth::{Browser, Caller, Key, sign_in_first, touch};

/// What a handler knows of the request.
pub struct Cx {
    /// `None`: nobody is signed in.
    pub caller: Option<Caller>,
    /// Where they are: see [`crate::auth::address`].
    pub address: IpAddr,
    pub browser: Browser,
}

impl Cx {
    pub fn caller(&self) -> Result<&Caller, ApiError> {
        self.caller.as_ref().ok_or_else(sign_in_first)
    }

    /// The id of the session, for what a leaked token must not reach.
    pub fn session(&self) -> Result<i64, ApiError> {
        match self.caller()?.key {
            Key::Session(id) => Ok(id),
            Key::Token(_) => Err(ApiError::new(ErrorCode::Forbidden, "Sign in with a browser to do this.")),
        }
    }
}

type Answer<'a> = Pin<Box<dyn Future<Output = Result<Value, ApiError>> + Send + 'a>>;
type Handler = for<'a> fn(&'a App, &'a Cx, Value) -> Answer<'a>;

macro_rules! handlers {
    ($(
        #[doc = $summary:literal]
        #[doc = $example:literal]
        $noun:ident . $verb:ident ($($positional:ident),*): $kind:ident, $who:ident, mcp: $mcp:literal, $in:ty => $out:ty;
    )*) => {
        /// In the order of `OPS`: both come from the one table.
        static HANDLERS: &[Handler] = &[$(|app, cx, input| Box::pin(async move {
            let input: $in = serde_json::from_value(input).map_err(|e| invalid(format!("Check the input: {e}.")))?;
            let output: $out = $noun::$verb(app, cx, input).await?;
            Ok(serde_json::to_value(output).map_err(crate::store::Error::from)?)
        })),*];
    };
}
moot_api::operations!(handlers);

/// An operation and its handler.
pub type Row = (&'static Op, &'static Handler);

pub fn find(id: &str) -> Option<Row> {
    OPS.iter().zip(HANDLERS).find(|(op, _)| op.id == id)
}

/// Runs an operation for whoever asks. HTTP and MCP both go through here.
pub async fn call(app: &App, cx: &Cx, (op, handler): Row, input: Result<Value, ApiError>) -> Result<Value, ApiError> {
    if op.who != Who::Anyone {
        cx.caller()?;
    }
    if app.limits {
        app.buckets.check(cx, op.id, input.as_ref().unwrap_or(&Value::Null))?;
    }
    admit(cx, op.who)?;
    // Only an object: serde would also fill the fields of a type from a list.
    let Value::Object(mut fields) = input? else { return Err(invalid("Send a JSON object.")) };
    // `null` and a field left out are the same, also for a field with a default.
    fields.retain(|_, value| !value.is_null());
    let output = handler(app, cx, Value::Object(fields)).await;
    // After the handler: the cookie of a new session goes before that of the one they came with.
    touch(app, cx).await;
    output
}

fn admit(cx: &Cx, who: Who) -> Result<(), ApiError> {
    if who == Who::Anyone {
        return Ok(());
    }
    if cx.caller()?.role == Role::Member && who == Who::Admin {
        return Err(ApiError::new(ErrorCode::Forbidden, "Only an admin can do this."));
    }
    Ok(())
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
    /// The longest page. Whoever asks for more gets this.
    const LONGEST: u32 = 1000;

    fn of(limit: u32, cursor: Option<&str>) -> Result<Self, ApiError> {
        if limit == 0 {
            return Err(invalid("Ask for 1 or more.").at("limit"));
        }
        let after = cursor.map_or(Ok(0), |cursor| {
            let id = cursor.parse().ok().filter(|id| *id > 0);
            id.ok_or_else(|| invalid("That cursor doesn’t work. Leave it out to start over.").at("cursor"))
        });
        Ok(Self { after: after?, limit: limit.min(Self::LONGEST) })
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

    use super::*;

    #[test]
    fn admit_asks_for_a_session_and_then_for_the_role() {
        let refusal = |role: Option<Role>, who| {
            let caller = role.map(|role| Caller { id: 1, role, key: Key::Session(1), used_at: None });
            let cx = Cx { caller, address: Ipv4Addr::LOCALHOST.into(), browser: Browser::default() };
            admit(&cx, who).err().map(|e| e.code)
        };
        let signed_in = [Role::Member, Role::Admin, Role::Owner].map(Some);
        for role in signed_in.into_iter().chain([None]) {
            assert_eq!(refusal(role, Who::Anyone), None);
        }
        assert_eq!(refusal(None, Who::Member), Some(ErrorCode::Unauthorized));
        assert_eq!(signed_in.map(|role| refusal(role, Who::Member)), [None, None, None]);
        assert_eq!(refusal(None, Who::Admin), Some(ErrorCode::Unauthorized));
        assert_eq!(signed_in.map(|role| refusal(role, Who::Admin)), [Some(ErrorCode::Forbidden), None, None]);
    }
}
