//! Compares an input with the schema of its operation or step, before the handler reads it, and says in our words what is wrong:
//! contract.md, section 1, "Errors".

use std::collections::HashMap;
use std::sync::LazyLock;

use moot_api::{ApiError, OPS, STEPS};
use serde_json::{Map, Value};

use super::invalid;
use crate::VERSION;

static SCHEMAS: LazyLock<HashMap<&str, Map<String, Value>>> = LazyLock::new(|| {
    let steps = STEPS.iter().map(|step| (step.id, step.input_schema()));
    OPS.iter().map(|op| (op.id, op.input_schema())).chain(steps).collect()
});

/// The name of a field, when some operation has one that is called so. Else it is what somebody typed, and that is not for the log.
pub fn known(field: &str) -> Option<&'static str> {
    let fields = SCHEMAS.values().filter_map(|schema| schema.get("properties")?.as_object());
    fields.into_iter().find_map(|fields| fields.get_key_value(field)).map(|(name, _)| name.as_str())
}

/// The first field that is wrong. `limit` is the one number that is lowered to the most there can be, and not refused.
pub fn check(id: &str, input: &mut Map<String, Value>) -> Result<(), ApiError> {
    let Some(schema) = SCHEMAS.get(id) else { return Ok(()) };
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
