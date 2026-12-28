//! Asks whether somebody means it, before something is destroyed: contract.md, section 1, "Asking first". For what a person has to say
//! yes to in the browser see `allow.rs`.

use std::pin::Pin;

use moot_api::{About, ApiError, ChannelRef, Limit, UserRef};
use serde::Serialize;
use serde_json::{Map, Value};

use super::{Cx, Place, Row, elsewhere, invalid};
use crate::{App, Server, store};

/// What a call would do, looked up before it does it.
pub struct Asked {
    /// With ids in the place of handles and names: what runs is what a person was told of.
    pub input: Value,
    /// What a person has to know, in names. `None`: this one needs no question, because nothing would change or nobody is hurt.
    pub lines: Option<Vec<String>>,
    /// What has to be the same still when a person says yes, where that is not the lines: a time in them moves by itself, and a handle can
    /// be somebody else's by then.
    fixed: Option<Vec<String>>,
    /// The answer, where nothing would change: then nobody has to say yes to it.
    pub already: Option<Value>,
}

impl Asked {
    pub fn new(input: impl Serialize, lines: Option<Vec<String>>) -> store::Result<Self> {
        Ok(Self { input: serde_json::to_value(input)?, lines, fixed: None, already: None })
    }

    pub fn already(input: impl Serialize, answer: impl Serialize) -> store::Result<Self> {
        Ok(Self { already: Some(serde_json::to_value(answer)?), ..Self::new(input, None)? })
    }

    pub fn fixed(self, what: Vec<String>) -> Self {
        Self { fixed: Some(what), ..self }
    }

    /// What a person said yes to.
    pub fn seen(&self) -> Vec<String> {
        self.fixed.clone().or(self.lines.clone()).unwrap_or_default()
    }
}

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
/// already. And whether it was a row that asked.
pub async fn meant(place: &Place, cx: &Cx, op: &Row, fields: Map<String, Value>) -> Result<(Value, bool), ApiError> {
    let is_sure = fields.get("sure").and_then(Value::as_bool).unwrap_or_default();
    let mut input = Value::Object(fields);
    let mut asked = false;
    let (shared, app) = place.parts();
    if let Some(second) = op.second {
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
    let destroys = op.on_top == Some(Limit::Destroys) && (asked || op.second.is_none());
    if shared.limits && destroys && !is_kind(cx)? {
        shared.buckets.check_destroys(cx)?;
    }
    Ok((input, asked))
}

/// What a question is about. The name of the workspace and of the row, and what they would do.
pub async fn about(app: Option<&App>, op: &Row, lines: Vec<String>, input: &Value) -> Result<About, ApiError> {
    let workspace = match app {
        Some(app) => Some(app.store.read(store::workspace).await?.name),
        None => None,
    };
    let mut input = input.as_object().cloned().unwrap_or_default();
    input.retain(|name, value| !["sure", "question"].contains(&name.as_str()) && !value.is_null());
    Ok(About { action: op.action.into(), workspace, lines, input })
}

/// The sentence has the server's own words only. What others wrote is in the lines.
fn sure_first(about: About) -> ApiError {
    let text = format!("{} Nothing happened yet. Send sure when you mean it.", about.question());
    ApiError { about: Some(Box::new(about)), ..invalid(text).at("sure") }
}

/// What a row was about, for the log: a word and a number, and never a name.
pub struct Hit {
    op: &'static str,
    on: &'static str,
    id: Option<i64>,
}

/// The fields that say it, the closest first. A person before the channel that they are put in or taken out of.
const HITS: [(&str, &str); 11] = [
    ("message_id", "message"),
    ("file_id", "file"),
    ("webhook_id", "webhook"),
    ("invite_id", "invite"),
    ("token_id", "token"),
    ("passkey_id", "passkey"),
    ("session_id", "session"),
    ("user", "user"),
    ("user_id", "user"),
    ("channel", "channel"),
    ("channel_id", "channel"),
];

impl Hit {
    pub async fn of(place: &Place, cx: &Cx, op: &Row, input: &Value) -> Self {
        let named = HITS.into_iter().find_map(|(field, on)| Some((on, input.get(field).filter(|one| !one.is_null())?)));
        // `channel` of `channel.create`: its number is in the answer.
        let Some((on, typed)) = named else {
            let noun = op.id.split('.').next().unwrap_or_default();
            // The number in its answer is that of the workspace.
            return Self { op: op.id, on: if op.id == "invite.join" { "workspace" } else { noun }, id: None };
        };
        let id = match (typed.as_i64(), typed.as_str(), place, &cx.asks.caller) {
            (Some(id), ..) => Some(id),
            // Without an id the call fails, and has no line.
            (None, Some(name), Place::Workspace(app), Some(me)) => {
                let (name, me) = (name.to_string(), me.id);
                let found = app.store.read(move |tx| match on {
                    "channel" => store::readable(tx, &ChannelRef::Name(name), me),
                    "user" => Ok(store::user(tx, &UserRef::Handle(name))?.id),
                    // A number that came as a text.
                    _ => Ok(name.parse().unwrap_or_default()),
                });
                found.await.ok().filter(|id| *id != 0)
            }
            _ => None,
        };
        Self { op: op.id, on, id }
    }

    pub fn log(self, cx: &Cx, answer: &Value) {
        cx.did(self.op, self.on, self.id.or_else(|| answer["id"].as_i64()));
    }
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
