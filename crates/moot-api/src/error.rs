use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Number, Time};

/// What went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Invalid,
    Unauthorized,
    NeedsPerson,
    Forbidden,
    NotFound,
    NoOperation,
    Conflict,
    Gone,
    TooLarge,
    RateLimited,
    Internal,
    Unavailable,
}

impl ErrorCode {
    pub const ALL: [Self; 12] = [
        Self::Invalid,
        Self::Unauthorized,
        Self::NeedsPerson,
        Self::Forbidden,
        Self::NotFound,
        Self::NoOperation,
        Self::Conflict,
        Self::Gone,
        Self::TooLarge,
        Self::RateLimited,
        Self::Internal,
        Self::Unavailable,
    ];

    /// All that there is to know of each: the HTTP status, how the command line exits, whether the same call may work later, and what it
    /// means.
    #[rustfmt::skip]
    const fn about(self) -> (u16, u8, bool, &'static str) {
        match self {
            Self::Invalid => (400, 2, false, "The input is wrong, or makes no sense for this thing. `field` says which part of it."),
            Self::Unauthorized => (401, 3, false, "No token or session came along, or one that does not work here."),
            Self::NeedsPerson => (403, 7, false, "A person has to say yes to it in the browser, at `open_url`. Then send the same again, with `question`."),
            Self::Forbidden => (403, 3, false, "You are known, and may not do this. With `open_url` it is only the token that may not."),
            Self::NotFound => (404, 4, false, "It is not there, or you may not know that it is."),
            Self::NoOperation => (404, 2, false, "This server has no such operation, has it at another address, or wants `POST`."),
            Self::Conflict => (409, 5, false, "Something stands in the way: a name is taken, a channel is archived, a `nonce` was used for another message."),
            Self::Gone => (410, 4, false, "A link, an address for a file or a question that has ended."),
            Self::TooLarge => (413, 2, false, "The request or the file is over the limit."),
            Self::RateLimited => (429, 6, true, "Too much at once. Wait `retry_after` seconds."),
            Self::Internal => (500, 1, false, "A mistake in moot. The log of the server says more."),
            Self::Unavailable => (503, 6, true, "The server is busy or stopping, or its disk is full. Try again later."),
        }
    }

    /// The one that is called so: `not_found`.
    pub fn named(name: &str) -> Option<Self> {
        serde_json::from_value(name.into()).ok()
    }

    /// What it is called: `not_found`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Unauthorized => "unauthorized",
            Self::NeedsPerson => "needs_person",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::NoOperation => "no_operation",
            Self::Conflict => "conflict",
            Self::Gone => "gone",
            Self::TooLarge => "too_large",
            Self::RateLimited => "rate_limited",
            Self::Internal => "internal",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn status(self) -> u16 {
        self.about().0
    }

    /// How the command line ends with it.
    pub fn exit(self) -> u8 {
        self.about().1
    }

    /// Whether the same call may work later.
    pub fn is_for_now(self) -> bool {
        self.about().2
    }

    pub fn meaning(self) -> &'static str {
        self.about().3
    }
}

/// What everybody reads who can do nothing about it.
pub const DID_NOT_WORK: &str = "That didn’t work. Try again.";
/// It says why already, so nobody has to look for it in the log.
pub const DISK_FULL: &str = "The server’s disk is full. Ask the person who runs it to make room.";

// Boxes keep it below 128 bytes: every `Result` has room for one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApiError {
    pub code: ErrorCode,
    /// One plain sentence that a person can act on.
    pub message: String,
    /// The input at fault. `null` when it is about none.
    pub field: Option<Box<str>>,
    /// Whole seconds to wait before the next try.
    pub retry_after: Option<u32>,
    /// The page where a person can solve it.
    #[schemars(extend("format" = "secret"))]
    pub open_url: Option<Box<str>>,
    /// What to send back, with the same input, to hear what a person said to it.
    #[schemars(extend("format" = "secret"))]
    pub question: Option<Box<str>>,
    /// When the question is over.
    pub expires_at: Option<Time>,
    /// What a browser with a session has to show again.
    pub prove: Option<Prove>,
    /// What a person has to say yes to.
    pub about: Option<Box<About>>,
    /// The number of this request. With it whoever runs the server finds in the log what happened. `null` when no server said this.
    #[serde(default)]
    pub request: Option<Number>,
}

/// The number that a person sees under an error of a server, as they can pass it on: only when something went wrong that they cannot know.
pub fn number_to_tell(code: Option<ErrorCode>, message: &str, request: Option<Number>) -> Option<Number> {
    let is_known = !matches!(code, Some(ErrorCode::Internal | ErrorCode::Unavailable)) || message == DISK_FULL;
    request.filter(|_| !is_known)
}

/// What shows that it is you.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Prove {
    Passkey,
    Provider,
}

/// What a question is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct About {
    /// What would be done, in the words of the operation.
    pub action: String,
    /// The name of the workspace. `null` when it is about the server.
    pub workspace: Option<String>,
    /// To whom or to what, in names. What others wrote stands between quotes.
    pub lines: Vec<String>,
    /// What to send with the yes: the input with ids for names. A name can belong to something else by then.
    pub input: Map<String, Value>,
}

impl About {
    /// `Delete a message for everyone?` So begins the refusal, and so asks a terminal.
    pub fn question(&self) -> String {
        format!("{}?", self.action)
    }

    /// What stands below that: what it hits, and where that is.
    pub fn below(&self) -> impl Iterator<Item = String> {
        let place = self.workspace.as_ref().map(|name| format!("In {name}."));
        self.lines.iter().cloned().chain(place)
    }
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            field: None,
            retry_after: None,
            open_url: None,
            question: None,
            expires_at: None,
            prove: None,
            about: None,
            request: None,
        }
    }

    /// The same, about this input.
    pub fn at(self, field: &str) -> Self {
        Self { field: Some(field.into()), ..self }
    }
}

/// The body of every answer that is not a 200.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ErrorBody {
    /// What went wrong, and what to do.
    pub error: ApiError,
}
