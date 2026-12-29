//! Asks whether somebody means it, before something is destroyed: contract.md, section 1, "Asking first". For what a person has to say
//! yes to in the browser see `allow.rs`.

use std::pin::Pin;

use moot_api::{About, ApiError, Limit};
use serde_json::{Map, Value};

use super::{Cx, Place, Row, elsewhere};
use crate::{App, Server, store};

pub use crate::preview::{Asked, sure_first};

type Look<'a> = Pin<Box<dyn Future<Output = Result<Asked, ApiError>> + Send + 'a>>;

/// The function `asks::<verb>` beside a handler. It makes the checks of the handler, and writes nothing.
#[derive(Clone, Copy)]
pub enum Asker {
    Server(for<'a> fn(&'a Server, &'a Cx, Value) -> Look<'a>),
    Workspace(for<'a> fn(&'a App, &'a Cx, Value) -> Look<'a>),
}

/// What a row has beside its handler when somebody is asked first.
#[derive(Clone, Copy)]
pub struct Second {
    pub asks: Asker,
    /// The input with its defaults filled in.
    pub in_full: fn(Value) -> Result<Value, ApiError>,
}

impl Second {
    pub async fn look(&self, place: &Place, cx: &Cx, op: &Row, input: Value) -> Result<Asked, ApiError> {
        match (self.asks, place) {
            (Asker::Server(asks), Place::Server(server)) => asks(server, cx, input).await,
            (Asker::Workspace(asks), Place::Workspace(app)) => asks(app, cx, input).await,
            _ => Err(elsewhere(op)),
        }
    }
}

/// The input for the handler, when it may run: whoever destroys something has said that they mean it, and has not destroyed too much
/// already.
pub async fn meant(place: &Place, cx: &Cx, op: &Row, fields: Map<String, Value>) -> Result<Value, ApiError> {
    let is_sure = fields.get("sure").and_then(Value::as_bool).unwrap_or_default();
    let mut input = Value::Object(fields);
    let mut asked = false;
    let (shared, app) = place.parts();
    if let Some(second) = op.second() {
        let found = second.look(place, cx, op, input).await?;
        input = found.input;
        if let Some(lines) = found.lines {
            if !is_sure {
                return Err(sure_first(about(app, op, lines, &input).await?));
            }
            asked = true;
        }
    }
    // An edit asks nobody and keeps nothing of the old text. And whoever lets a team into a channel destroys nothing; a program that does it can be a thief's.
    let is_kind = |cx: &Cx| Ok::<_, ApiError>(op.id == "channel.add_member" && cx.caller()?.token().is_none());
    let destroys = op.on_top == Some(Limit::Destroys) && (asked || op.second().is_none());
    if shared.limits && destroys && !is_kind(cx)? {
        shared.buckets.check_destroys(cx)?;
    }
    Ok(input)
}

/// What a question is about. The name of the workspace and of the row, and what they would do.
pub async fn about(app: Option<&App>, op: &Row, lines: Vec<String>, input: &Value) -> Result<About, ApiError> {
    let workspace = match app {
        Some(app) => Some(app.store.read(store::workspace).await?.name),
        None => None,
    };
    Ok(crate::preview::about(workspace, op, lines, input))
}

/// `1,240`
pub fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut shown = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            shown.push(',');
        }
        shown.push(digit);
    }
    shown
}
