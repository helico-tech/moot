//! What someone is asked to confirm, after the operation has checked its target.
use crate::{input::invalid, row::Row, store};
use moot_api::{About, ApiError};
use serde::Serialize;
use serde_json::Value;

/// What a call would do, looked up before it does it.
#[cfg_attr(target_arch = "wasm32", derive(Serialize, serde::Deserialize))]
pub struct Asked {
    /// With ids in the place of handles and names: what runs is what a person was told of.
    pub input: Value,
    /// A server account handle or workspace address can be reused. Never part of About or the input.
    #[cfg_attr(target_arch = "wasm32", serde(skip))]
    pub target_id: Option<i64>,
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
        Ok(Self { input: serde_json::to_value(input)?, lines, fixed: None, already: None, target_id: None })
    }

    pub fn already(input: impl Serialize, answer: impl Serialize) -> store::Result<Self> {
        Ok(Self { already: Some(serde_json::to_value(answer)?), ..Self::new(input, None)? })
    }

    pub fn target(self, id: i64) -> Self {
        Self { target_id: Some(id), ..self }
    }

    pub fn fixed(self, what: Vec<String>) -> Self {
        Self { fixed: Some(what), ..self }
    }

    /// What a person said yes to.
    pub fn seen(&self) -> Vec<String> {
        self.fixed.clone().or(self.lines.clone()).unwrap_or_default()
    }
}

pub(crate) fn replaced() -> ApiError {
    ApiError::new(moot_api::ErrorCode::Conflict, "This question is over. Check the name and start a new request.")
}

pub fn about(workspace: Option<String>, op: &Row, lines: Vec<String>, input: &Value) -> About {
    let mut input = input.as_object().cloned().unwrap_or_default();
    input.retain(|name, value| !["sure", "question"].contains(&name.as_str()) && !value.is_null());
    About { action: op.action.into(), workspace, lines, input }
}

/// The sentence has the server's own words only. What others wrote is in the lines.
pub fn sure_first(about: About) -> ApiError {
    let text = format!("{} Nothing happened yet. Send sure when you mean it.", about.question());
    ApiError { about: Some(Box::new(about)), ..invalid(text).at("sure") }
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
