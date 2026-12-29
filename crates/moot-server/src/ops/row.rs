//! Lookup is common to both hosts. A row is metadata, not permission to run its handler.
use moot_api::{ApiError, ErrorCode, Limit, OPS, Right, STEPS, Scope, Who};

use crate::VERSION;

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
