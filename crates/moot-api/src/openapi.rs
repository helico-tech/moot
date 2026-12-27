//! The OpenAPI document, made from the table.

use schemars::generate::{Contract, SchemaSettings};
use schemars::{Schema, SchemaGenerator};
use serde_json::{Map, Value, json};

use crate::{ErrorBody, Event, OPS, STEPS, Scope, Who};

/// `docs/openapi.json`, byte for byte.
pub fn openapi() -> String {
    format!("{:#}\n", build().0)
}

fn generator(contract: Contract) -> SchemaGenerator {
    let settings = SchemaSettings::draft2020_12().with(|s| {
        s.definitions_path = "/components/schemas".into();
        s.meta_schema = None;
        s.contract = contract;
    });
    settings.into_generator()
}

/// The types of the answers, as a client is to read them: nothing in one is closed, so that a value, a field or a type of event more
/// is never a break.
fn open(mut types: Map<String, Value>) -> Map<String, Value> {
    name_events(&mut types);
    let lists: Map<_, _> =
        types.iter().filter(|(_, one)| values(one).is_some()).map(|(n, s)| (n.clone(), s.clone())).collect();
    types.retain(|name, _| !lists.contains_key(name));
    types.values_mut().for_each(|one| open_one(one, &lists));
    types
}

/// The words of a list of values: all that such a schema allows. One that allows a single word says which of several it is.
fn values(schema: &Value) -> Option<Vec<&str>> {
    if let Some(words) = schema["enum"].as_array() {
        return words.iter().map(Value::as_str).collect();
    }
    // This is how one looks whose values have a text of their own.
    let each = schema["oneOf"].as_array()?.iter().map(|one| match values(one) {
        Some(words) => Some(words),
        None => Some(vec![one["const"].as_str()?]),
    });
    Some(each.collect::<Option<Vec<_>>>()?.concat())
}

/// Each list becomes a plain text that says what there is today, and each object can have more.
fn open_one(schema: &mut Value, lists: &Map<String, Value>) {
    let named = schema["$ref"].as_str().and_then(|to| lists.get(to.rsplit('/').next()?));
    let list = named.cloned().unwrap_or_else(|| schema.clone());
    if let Some(words) = values(&list) {
        let text = schema["description"].as_str().or(list["description"].as_str()).unwrap_or_default();
        let today = words.iter().map(|word| format!("`{word}`")).collect::<Vec<_>>().join(", ");
        let text = format!("{text} Today: {today}. More can come.");
        *schema = json!({"type": "string", "description": text.trim_start(), "x-values": words});
        return;
    }
    if schema["additionalProperties"] == false
        && let Some(object) = schema.as_object_mut()
    {
        object.remove("additionalProperties");
    }
    match schema {
        Value::Object(all) => all.values_mut().for_each(|one| open_one(one, lists)),
        Value::Array(all) => all.iter_mut().for_each(|one| open_one(one, lists)),
        _ => {}
    }
}

/// `Event` is a choice between types that have a name, by `type`: `MessageCreatedEvent`. Else a generated client calls them `Event1`.
fn name_events(types: &mut Map<String, Value>) {
    let mut event = types.remove("Event").unwrap_or_default();
    let (mut refs, mut mapping) = (Vec::new(), Map::new());
    for mut one in event["oneOf"].as_array_mut().map(std::mem::take).unwrap_or_default() {
        let kind = one["properties"]["type"]["const"].as_str().unwrap_or_default().to_string();
        let mut name: String = kind.split('.').map(capitalized).collect();
        name.push_str("Event");
        for (field, schema) in event["properties"].as_object().into_iter().flatten() {
            one["properties"][field] = schema.clone();
        }
        if let (Some(all), Some(more)) = (one["required"].as_array_mut(), event["required"].as_array()) {
            all.extend(more.iter().cloned());
        }
        let path = format!("#/components/schemas/{name}");
        refs.push(json!({"$ref": path}));
        mapping.insert(kind, json!(path));
        types.insert(name, one);
    }
    let choice = json!({
        "description": event["description"],
        "oneOf": refs,
        "discriminator": {"propertyName": "type", "mapping": mapping},
    });
    types.insert("Event".into(), choice);
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// What makes the schema of an input or an output.
type Shape = fn(&mut SchemaGenerator) -> Schema;

/// The document, and the names of types whose input and output shapes differ.
fn build() -> (Value, Vec<String>) {
    // An input may leave out a field with a default; an output always has it. So: one generator each.
    let (mut input, mut output) = (generator(Contract::Deserialize), generator(Contract::Serialize));
    let error = output.subschema_for::<ErrorBody>();
    // Not named by any path but that of `event.list`, and the web app needs its type.
    output.subschema_for::<Event>();
    let mut paths = Map::new();
    let mut call = |id: &str, summary: &str, scope, who, (takes, gives): (Shape, Shape), more: Value| {
        let mut post = json!({
            "operationId": id,
            "summary": summary,
            "tags": [id.split('.').next()],
            "requestBody": {"required": true, "content": {"application/json": {"schema": takes(&mut input)}}},
            "responses": {
                "200": {"description": "Done", "content": {"application/json": {"schema": gives(&mut output)}}},
                "default": {"description": "Not done", "content": {"application/json": {"schema": error}}},
            },
        });
        if who == Who::Anyone {
            post["security"] = json!([]);
        } else if scope == Scope::Server && more.get("x-step-of").is_some() {
            post["security"] = json!([{"session": []}]);
        }
        if let (Some(post), Value::Object(more)) = (post.as_object_mut(), more) {
            post.extend(more);
        }
        let (path, item) = match scope {
            Scope::Server => (format!("/api/v1/{id}"), json!({"post": post})),
            Scope::Workspace => {
                let address =
                    json!([{"name": "workspace", "in": "path", "required": true, "schema": {"type": "string"}}]);
                (format!("/{{workspace}}/api/v1/{id}"), json!({"parameters": address, "post": post}))
            }
        };
        paths.insert(path, item);
    };
    for op in OPS {
        let details = op.details();
        let more = if details.is_empty() { json!({}) } else { json!({"description": details}) };
        call(op.id, op.summary(), op.scope, op.who, (op.input, op.output), more);
    }
    for step in STEPS {
        // No program needs one: they are here for the pages of moot, whose types come from this document.
        let more = json!({"x-step-of": step.of});
        call(step.id, step.summary(), step.scope, step.who, (step.input, step.output), more);
    }
    let mut schemas = input.take_definitions(true);
    let mut clash = Vec::new();
    for (name, schema) in open(output.take_definitions(true)) {
        if schemas.get(&name).is_some_and(|other| *other != schema) {
            clash.push(name.clone());
        }
        schemas.insert(name, schema);
    }
    let document = json!({
        "openapi": "3.1.0",
        "info": {"title": "moot", "version": env!("CARGO_PKG_VERSION")},
        "servers": [{"url": "/"}],
        "security": [{"token": []}, {"session": []}],
        "paths": paths,
        "components": {
            "schemas": schemas,
            "securitySchemes": {
                "token": {
                    "type": "http", "scheme": "bearer",
                    "description": "Each opens one door. For a path with a workspace in it: one made there, `moot_…`. For the others: one \
                        of the server, `moot_server_…`.",
                },
                "session": {
                    "type": "apiKey", "in": "cookie", "name": "moot_session",
                    "description": "On plain HTTP with the port of the address behind it, when there is one: \
                        `moot_session_8484`. On HTTPS `__Host-moot_session`.",
                },
            },
        },
    });
    (document, clash)
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_name_one_shape() {
        let clash = super::build().1;
        assert!(clash.is_empty(), "as an input and as an output these types differ, so each needs two: {clash:?}");
    }
}
