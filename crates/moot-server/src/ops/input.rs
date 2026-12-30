//! Compares an input with the schema of its operation or step, before the handler reads it, and says in our words what is wrong:
//! contract.md, section 1, "Errors".

use std::sync::LazyLock;

use moot_api::{ApiError, ErrorCode, List, OPS, STEPS, SendMessage};
use serde_json::{Map, Value};

use crate::row::{Row, Slot};
use crate::{VERSION, text};

pub fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Invalid, message)
}

pub fn broke_off() -> ApiError {
    invalid("The request broke off.")
}

pub fn too_large() -> ApiError {
    ApiError::new(ErrorCode::TooLarge, "That is too much for one request.")
}

/// Decode a bounded request body. No form on another site can send this content type.
pub fn json(content_type: Option<&str>, body: &[u8]) -> Result<Value, ApiError> {
    let kind = content_type.and_then(|v| v.split(';').next());
    if !kind.is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json")) {
        return Err(invalid("Send JSON, with Content-Type: application/json."));
    }
    if body.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    serde_json::from_slice(body)
        .map_err(|e| invalid(format!("That is not JSON. It goes wrong at line {}, column {}.", e.line(), e.column())))
}

/// After admission, before confirmation or the typed handler. Never accept a list as a struct.
pub fn fields(row: &Row, input: Value) -> Result<Map<String, Value>, ApiError> {
    let Value::Object(mut fields) = input else { return Err(invalid("Send a JSON object.")) };
    // `null` and a field left out are the same, also for a field with a default.
    fields.retain(|_, value| !value.is_null());
    check(row, &mut fields)?;
    Ok(fields)
}

pub fn read<T: serde::de::DeserializeOwned>(input: Value) -> Result<T, ApiError> {
    serde_json::from_value(input).map_err(|_| invalid("moot cannot read this input."))
}

/// Which page of a list is asked for: contract.md, section 1, "Lists". A list is in the order of its ids, so its cursor is the
/// last id of the page before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    pub after: i64,
    limit: u32,
}

impl Page {
    /// `limit`: the type of the input says how few and how many.
    pub fn of(limit: u32, cursor: Option<&str>) -> Result<Self, ApiError> {
        let after = cursor.map_or(Ok(0), |cursor| {
            let id = cursor.parse().ok().filter(|id| *id > 0);
            id.ok_or_else(|| invalid("That cursor doesn’t work. Leave it out to start over.").at("cursor"))
        });
        Ok(Self { after: after?, limit })
    }

    /// How many to read: one more than the page has, to see whether there is another page.
    pub fn most(self) -> u32 {
        self.limit + 1
    }

    /// The answer, from what was read.
    pub fn list<T>(self, mut items: Vec<T>, id: impl Fn(&T) -> i64) -> List<T> {
        let truncated = items.len() > self.limit as usize;
        items.truncate(self.limit as usize);
        let next_cursor = items.last().filter(|_| truncated).map(|last| id(last).to_string());
        List { count: items.len() as u32, limit: self.limit, truncated, next_cursor, items }
    }
}

/// The exact text for the nonce comparison, storage and mentions in `message.send`.
pub fn message_text(input: &SendMessage) -> Result<String, ApiError> {
    const MOST_FILES: usize = 10;
    let text = text::message(&input.text).map_err(|e| e.at("text"))?;
    if text.is_empty() && input.file_ids.is_empty() {
        return Err(invalid("Write something first.").at("text"));
    }
    if input.file_ids.len() > MOST_FILES {
        return Err(invalid(format!("You can add {MOST_FILES} files at a time.")).at("file_ids"));
    }
    input.nonce.as_deref().map_or(Ok(()), text::nonce).map_err(|e| e.at("nonce"))?;
    Ok(text)
}

static SCHEMAS: LazyLock<Vec<Map<String, Value>>> = LazyLock::new(|| {
    let steps = STEPS.iter().map(|step| step.input_schema());
    OPS.iter().map(|op| op.input_schema()).chain(steps).collect()
});

/// The name of a field, when some operation has one that is called so. Else it is what somebody typed, and that is not for the log.
pub fn known(field: &str) -> Option<&'static str> {
    let fields = SCHEMAS.iter().filter_map(|schema| schema.get("properties")?.as_object());
    fields.into_iter().find_map(|fields| fields.get_key_value(field)).map(|(name, _)| name.as_str())
}

/// The first field that is wrong. `limit` is the one number that is lowered to the most there can be, and not refused.
fn check(row: &Row, input: &mut Map<String, Value>) -> Result<(), ApiError> {
    let id = row.id;
    let index = match row.slot {
        Slot::Operation(i) => i,
        Slot::Step(i) => OPS.len() + i,
    };
    let schema = SCHEMAS.get(index).ok_or_else(|| crate::row::no_operation(id))?;
    let none = Map::new();
    let fields = schema.get("properties").and_then(Value::as_object).unwrap_or(&none);
    // First: a name with a mistake in it is also one that is missing.
    if let Some(name) = input.keys().find(|name| !fields.contains_key(*name)) {
        let name: String = name.chars().take(64).collect();
        let known = fields.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
        let known = if known.is_empty() { format!("{id} takes no input.") } else { format!("It knows {known}.") };
        return Err(invalid(format!("This moot ({VERSION}) does not know {name}. {known}")).at(&name));
    }
    let needed: Vec<_> = schema.get("required").and_then(Value::as_array).into_iter().flatten().collect();
    for (name, field) in fields {
        let Some(value) = input.get_mut(name) else {
            if needed.iter().any(|one| *one == name) {
                return Err(invalid(format!("{name} is missing. It is {}.", what(field))).at(name));
            }
            continue;
        };
        if !fits(field, value) {
            return Err(invalid(format!("{name} is {}.", what(field))).at(name));
        }
        let (Some(number), least, most) = (value.as_i64(), field["minimum"].as_i64(), field["maximum"].as_i64()) else {
            continue;
        };
        let (low, high) = (least.is_some_and(|least| number < least), most.is_some_and(|most| number > most));
        match (least, most) {
            (_, Some(most)) if high && name == "limit" => *value = most.into(),
            (Some(least), _) if low && name == "limit" => {
                return Err(invalid(format!("limit is {least} or more.")).at(name));
            }
            (Some(least), Some(most)) if low || high => {
                return Err(invalid(format!("{name} is {least} to {most}.")).at(name));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The types in a schema. One that takes two of them, or `null`, has a list or an `anyOf`.
fn each_type<'a>(schema: &'a Value, all: &mut Vec<(&'a str, &'a Value)>) {
    let types = schema["type"].as_array().into_iter().flatten().chain([&schema["type"]]);
    all.extend(types.filter_map(Value::as_str).filter(|kind| *kind != "null").map(|kind| (kind, schema)));
    schema["anyOf"].as_array().into_iter().flatten().for_each(|one| each_type(one, all));
}

fn fits(schema: &Value, value: &Value) -> bool {
    let mut types = Vec::new();
    each_type(schema, &mut types);
    types.into_iter().any(|(kind, schema)| match kind {
        "integer" => value.is_i64(),
        "string" => value.is_string() && schema["enum"].as_array().is_none_or(|words| words.contains(value)),
        "boolean" => value.is_boolean(),
        "array" => value.as_array().is_some_and(|all| all.iter().all(|one| fits(&schema["items"], one))),
        "object" => value.is_object(),
        _ => false,
    })
}

/// What stands behind "is" in the sentence.
fn what(schema: &Value) -> String {
    let mut types = Vec::new();
    each_type(schema, &mut types);
    // `When`: it takes a number too, but who gets it wrong is told how a person types it.
    if types.iter().any(|(_, schema)| schema["format"] == "unix-ms") {
        return "a date (2026-03-12), or how long ago (3d, 12h)".into();
    }
    let each = types.into_iter().map(|(kind, schema)| match kind {
        "integer" => "a whole number".into(),
        "string" => match schema["enum"].as_array() {
            Some(words) => either(words.iter().filter_map(Value::as_str).map(String::from).collect()),
            None => "text".into(),
        },
        "boolean" => "true or false".into(),
        "array" => format!("a list. Each is {}", what(&schema["items"])),
        _ => "a JSON object".into(),
    });
    either(each.collect())
}

/// `all, mentions or none`
fn either(mut words: Vec<String>) -> String {
    let last = words.pop().unwrap_or_default();
    if words.is_empty() { last } else { format!("{} or {last}", words.join(", ")) }
}
