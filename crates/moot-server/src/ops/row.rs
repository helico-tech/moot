//! Lookup is common to both hosts. A row is metadata, not permission to run its handler.
use moot_api::{ApiError, ErrorCode, Kind, Limit, OPS, Right, STEPS, Scope, Who};

use crate::VERSION;
use serde_json::Value;

/// The tables of handlers are generated in exactly the same order as OPS and STEPS.
#[derive(Clone, Copy)]
pub(crate) enum Slot {
    Operation(usize),
    Step(usize),
}

#[derive(Clone, Copy)]
pub struct Row {
    pub id: &'static str,
    pub scope: Scope,
    pub who: Who,
    /// `None`: a step, whose handler says what it takes.
    pub right: Option<Right>,
    pub limit: Limit,
    pub on_top: Option<Limit>,
    pub action: &'static str,
    pub(crate) slot: Slot,
}

impl Row {
    pub fn noting(&self) -> Option<moot_api::Noting> {
        match self.slot {
            Slot::Operation(i) => OPS.get(i)?.noting,
            Slot::Step(_) => None,
        }
    }

    /// It changes nothing, so its answer is true even when nothing can be stored.
    pub fn only_looks(&self) -> bool {
        matches!(self.slot, Slot::Operation(i) if OPS.get(i).is_some_and(|op| op.kind == Kind::Query))
    }

    pub fn needs_a_person(&self) -> bool {
        matches!(self.right, Some(Right::Passkey | Right::Browser))
    }
}

pub fn find(id: &str) -> Option<Row> {
    if let Some((index, op)) = OPS.iter().enumerate().find(|(_, op)| op.id == id) {
        return Some(Row {
            id: op.id,
            scope: op.scope,
            who: op.who,
            right: Some(op.right),
            limit: op.limit(),
            on_top: op.limit_on_top(),
            action: op.summary(),
            slot: Slot::Operation(index),
        });
    }
    let (index, step) = STEPS.iter().enumerate().find(|(_, step)| step.id == id)?;
    Some(Row {
        id: step.id,
        scope: step.scope,
        who: step.who,
        right: None,
        limit: step.limit(),
        on_top: None,
        action: step.summary(),
        slot: Slot::Step(index),
    })
}

/// For one that this server does not have. The same in every workspace, also in one that is not there.
pub fn no_operation(id: &str) -> ApiError {
    // Never echo a wrong address. Only a short noun.verb can name a missing operation.
    let is_word = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if id == "openapi.json"
        || id.len() > 64
        || !id.split_once('.').is_some_and(|(noun, verb)| is_word(noun) && is_word(verb))
    {
        return crate::identity::nothing_here();
    }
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

/// Compare retries with defaults filled in, using the very input type named in the table.
type InFull = fn(Value) -> Result<Value, ApiError>;

macro_rules! approval_input {
    (passkey, $ty:ident) => { approval_input!(@ $ty) };
    (browser, $ty:ident) => { approval_input!(@ $ty) };
    ($right:ident, $ty:ident) => { None };
    (@ $ty:ident) => {
        Some(|input| Ok(serde_json::to_value(crate::input::read::<moot_api::$ty>(input)?).map_err(crate::store::Error::from)?))
    };
}

macro_rules! approval_inputs {
    ($($scope:ident {$(
        $(#[doc = $text:literal])+
        $noun:ident . $verb:ident ($($positional:ident),*):
            $kind:ident, $who:ident, $right:ident, $again:ident, $in:ident => $out:ty $(, $note:ident)?;
    )*})*) => {
        static INPUTS: &[Option<InFull>] = &[$($(approval_input!($right, $in),)*)*];
    };
}
moot_api::operations!(approval_inputs);

impl Row {
    pub fn in_full(&self, input: Value) -> Result<Value, ApiError> {
        let fill = match self.slot {
            Slot::Operation(i) => INPUTS.get(i).copied().flatten(),
            Slot::Step(_) => None,
        };
        fill.ok_or_else(|| no_operation(self.id))?(input)
    }
}
