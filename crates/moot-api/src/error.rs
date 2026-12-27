use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Time;

/// What went wrong. Whoever does not know the code goes by the HTTP status and shows the message.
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
    /// The HTTP status.
    pub fn status(self) -> u16 {
        match self {
            Self::Invalid => 400,
            Self::Unauthorized => 401,
            Self::NeedsPerson | Self::Forbidden => 403,
            Self::NotFound | Self::NoOperation => 404,
            Self::Conflict => 409,
            Self::Gone => 410,
            Self::TooLarge => 413,
            Self::RateLimited => 429,
            Self::Internal => 500,
            Self::Unavailable => 503,
        }
    }
}

// Boxes keep it below 128 bytes: every `Result` has room for one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApiError {
    pub code: ErrorCode,
    /// One plain sentence that a person can act on.
    pub message: String,
    /// The input at fault.
    pub field: Option<String>,
    /// Whole seconds to wait.
    pub retry_after: Option<u32>,
    /// The page where a person can solve it.
    pub open_url: Option<Box<str>>,
    /// What to send back to hear what a person said to it.
    pub question: Option<Box<str>>,
    /// When the question is over.
    pub expires_at: Option<Time>,
    /// What a browser with a session has to show again.
    pub prove: Option<Prove>,
    /// What a person has to say yes to.
    pub about: Option<Box<About>>,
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
    pub error: ApiError,
}
