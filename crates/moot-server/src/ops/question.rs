//! Asks whether somebody means it, before something is destroyed: contract.md, section 1, "Asking first".

use std::pin::Pin;

use moot_api::{About, ApiError, Right};
use serde::Serialize;
use serde_json::{Map, Value};

use super::{Cx, Row, invalid};
use crate::{App, store, time};

/// What a call would do, looked up before it does it.
pub struct Asked {
    /// With ids in the place of handles and names: what runs is what a person was told of.
    input: Value,
    /// What a person has to know, in names. `None`: this one needs no question, because nothing would change or nobody is hurt.
    lines: Option<Vec<String>>,
}

impl Asked {
    pub fn new(input: impl Serialize, lines: Option<Vec<String>>) -> store::Result<Self> {
        Ok(Self { input: serde_json::to_value(input)?, lines })
    }
}

/// The function `asks::<verb>` beside a handler. It makes the checks of the handler, and writes nothing.
pub type Asker =
    for<'a> fn(&'a App, &'a Cx, Value) -> Pin<Box<dyn Future<Output = Result<Asked, ApiError>> + Send + 'a>>;

/// The input for the handler, when it may run: whoever destroys something has said that they mean it, and has not destroyed too much
/// already. And whether it was a row that asked.
pub async fn meant(app: &App, cx: &Cx, op: &Row, fields: Map<String, Value>) -> Result<(Value, bool), ApiError> {
    let is_sure = fields.get("sure").and_then(Value::as_bool).unwrap_or_default();
    let mut input = Value::Object(fields);
    let mut asked = false;
    if let Some(asks) = op.asks {
        let found = asks(app, cx, input).await?;
        input = found.input;
        if let Some(lines) = found.lines {
            if !is_sure {
                return Err(question(app, op.action, lines).await?);
            }
            asked = true;
        }
    }
    // An edit keeps nothing of the old text.
    if app.limits && (asked || op.id == "message.edit") {
        app.buckets.check_destroys(cx.caller()?)?;
    }
    Ok((input, asked))
}

/// The sentence has the server's own words only. What others wrote is in the lines.
async fn question(app: &App, action: &str, lines: Vec<String>) -> Result<ApiError, ApiError> {
    let workspace = app.store.read(store::workspace).await?.name;
    let about = About { action: action.into(), workspace: Some(workspace), lines };
    let text = format!("{} Nothing happened yet. Send sure when you mean it.", about.question());
    Ok(ApiError { about: Some(Box::new(about)), ..invalid(text).at("sure") })
}

/// For the log, once a token did what destroys something, or what only one that may manage can: when, who, with which token, and what it
/// hit. Ids and handles, and never a text or a name.
pub fn line(app: &App, cx: &Cx, op: &Row, asked: bool, input: &Value) -> Option<String> {
    let caller = cx.asks.caller.as_ref()?;
    let token = caller.token()?;
    if !asked && !matches!(op.right, Some(Right::Manage | Right::Passkey)) {
        return None;
    }
    let is_id = |name: &str| name.ends_with("_id") || matches!(name, "channel" | "user" | "handle");
    let hit = input.as_object().into_iter().flatten().filter(|(name, value)| is_id(name) && !value.is_null());
    // As JSON, so nothing that was typed ends the line.
    let hit: String = hit.map(|(name, value)| format!(" {name}={value}")).collect();
    let (now, user) = (time::show(app.clock.now().0), caller.id);
    Some(format!("{now} /{}: {}{hit}, by user {user} with token {token}", app.address, op.id))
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
