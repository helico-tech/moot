//! The OpenAPI document, made from the table.

use schemars::generate::{Contract, SchemaSettings};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde_json::{Map, Value, json};

use crate::{
    Again, Delivered, ErrorBody, ErrorCode, Event, Limit, Number, OPS, Op, ROUTES, Right, STEPS, Scope, Who, event,
};

/// What stays: contract.md, section 1, "What can be added", has it word for word.
pub const PROMISE: &str = "From 1.0.0 on, within v1, nothing is taken away and nothing asks for more. Operations, fields that may be left out, \
    fields in an answer, types of events, codes and values are added. A client passes over what it does not know. What should go is marked \
    `deprecated`, goes on working, and leaves with v2.";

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

/// What a client does with a value of this list that it does not know. The web app does the same.
fn otherwise(list: &str) -> &'static str {
    match list {
        "ErrorCode" => "Go by the HTTP status when you do not know it, and show the message.",
        "ChannelKind" => "Treat one that you do not know as `private`.",
        "UserKind" => "Treat one that you do not know as `human`.",
        "Role" => "Treat one that you do not know as `member`.",
        _ => "Show one that you do not know as it is.",
    }
}

/// Each list becomes a plain text that says what there is today, and each object can have more.
fn open_one(schema: &mut Value, lists: &Map<String, Value>) {
    let named = schema["$ref"].as_str().and_then(|to| lists.get(to.rsplit('/').next()?));
    let list = named.cloned().unwrap_or_else(|| schema.clone());
    if let Some(words) = values(&list) {
        let text = schema["description"].as_str().or(list["description"].as_str()).unwrap_or_default();
        let today = words.iter().map(|word| format!("`{word}`")).collect::<Vec<_>>().join(", ");
        let name = schema["$ref"].as_str().and_then(|to| to.rsplit('/').next()).unwrap_or_default();
        let text = format!("{text} Today: {today}. More can come. {}", otherwise(name));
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
        one["properties"]["type"]["description"] = "It says what is in `data`.".into();
        one["properties"]["data"]["description"] = "What happened.".into();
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

fn who(who: Who) -> &'static str {
    match who {
        Who::Anyone => "anyone",
        Who::Account => "account",
        Who::ServerAdmin => "server_admin",
        Who::Member => "member",
        Who::Admin => "admin",
    }
}

fn right(right: Right) -> &'static str {
    match right {
        Right::Read => "read",
        Right::Write => "write",
        Right::Manage => "manage",
        Right::Passkey => "passkey",
        Right::Browser => "browser",
    }
}

/// What a program has to know of an operation and what OpenAPI has no field for: `info` says what each means.
fn about(op: &Op) -> Value {
    let mut limit = op.limit().shown();
    if let Some(more) = op.limit_on_top() {
        limit["on_top"] = more.shown();
    }
    json!({
        "who": who(op.who),
        "right": right(op.right),
        "asks": match op.right {
            Right::Passkey => Some("passkey"),
            Right::Browser => Some("browser"),
            _ => op.asks_for_sure().then_some("sure"),
        },
        "again": match op.again {
            Again::Same => "same",
            Again::Refused => "refused",
            Again::Another => "another",
        },
        "limit": limit,
        "errors": op.errors(),
        "command": op.command(),
        "tool": op.tool,
    })
}

/// The answers with an error: one for each HTTP status, which can stand for two codes. Each is written once, in `components`.
fn refusals(codes: &[ErrorCode], error: &Schema, all: &mut Map<String, Value>) -> Map<String, Value> {
    let mut answers = Map::new();
    for same in codes.chunk_by(|a, b| a.status() == b.status()) {
        let names: Vec<_> = same.iter().filter_map(|code| Some(json!(code).as_str()?.to_string())).collect();
        let texts: Vec<_> =
            names.iter().zip(same).map(|(name, code)| format!("`{name}`: {}", code.meaning())).collect();
        let name = names.join("_or_");
        let status = same.first().map_or(0, |code| code.status()).to_string();
        answers.insert(status, json!({"$ref": format!("#/components/responses/{name}")}));
        let one = json!({"description": texts.join(" "), "content": {"application/json": {"schema": error}}});
        all.entry(name).or_insert(one);
    }
    answers
}

/// How to begin, for whoever has nothing but this document.
fn start() -> String {
    let mut errors = String::from("| Code | Status | Try again later | What it means |\n|---|---:|---|---|");
    for code in ErrorCode::ALL {
        let (name, again) = (json!(code), if code.is_for_now() { "yes" } else { "no" });
        let name = name.as_str().unwrap_or_default();
        errors.push_str(&format!("\n| `{name}` | {} | {again} | {} |", code.status(), code.meaning()));
    }
    include_str!("start.md").replace("{errors}", &errors).replace("{promise}", PROMISE).trim_end().to_string()
}

fn at_a_workspace() -> Value {
    json!({
        "name": "workspace", "in": "path", "required": true, "schema": {"type": "string"},
        "description": "The address of the workspace: `harbour-bikes`.",
    })
}

/// The ways that are no operation. They have no `operationId`: that is the name of an operation or a step.
fn add_routes(paths: &mut Map<String, Value>, output: &mut SchemaGenerator) {
    for route in ROUTES {
        let security = match route.who {
            Who::Anyone => json!([]),
            _ if route.takes_a_key => json!([{"token": []}, {"session": []}, {"key": []}]),
            _ => json!([{"token": []}, {"session": []}]),
        };
        let mut one = json!({
            "summary": route.summary,
            "tags": ["routes"],
            "security": security,
            "x-moot": {"who": who(route.who), "right": route.right.map(right), "limit": route.limit.map(Limit::shown)},
        });
        if !route.details.is_empty() {
            one["description"] = route.details.into();
        }
        if let (Some(one), Value::Object(more)) = (one.as_object_mut(), (route.shape)(output)) {
            one.extend(more);
        }
        let mut item = json!({route.method: one});
        if route.path.starts_with("/{workspace}") {
            item["parameters"] = json!([at_a_workspace()]);
        }
        paths.insert(route.path.into(), item);
    }
}

/// What an outgoing webhook sends: contract.md, section 8, "Outgoing".
fn webhook(output: &mut SchemaGenerator) -> Value {
    let header = |name: &str, text: &str| json!({"name": name, "in": "header", "required": true, "description": text, "schema": {"type": "string"}});
    let body = json!({"allOf": [event::any(output), output.subschema_for::<Delivered>()]});
    json!({
        "summary": "Get what happens in public channels",
        "description": "moot posts each stored event to the `url` of an outgoing webhook, one after the other. It has the form of Standard \
            Webhooks, so a library that is there checks the signature. An event that did not arrive comes again, after 5 seconds, 30 \
            seconds, 2 minutes, 10 minutes, and then every 30 minutes; the later ones wait. After 3 days it is left out, and the next one \
            says `missed`. The same event can come twice.",
        "security": [],
        "parameters": [
            header("webhook-id", "The webhook and the `seq`: `4-812`. The same at each try, so one that you had is the same event again."),
            header("webhook-timestamp", "Unix seconds, new at each try. Refuse one that is more than 5 minutes away."),
            header(
                "webhook-signature",
                "`v1,` and the base64 of HMAC-SHA256 over `<webhook-id>.<webhook-timestamp>.<body>`. The key is what stands behind `whsec_` in the \
                 secret, in base64.",
            ),
        ],
        "requestBody": {"required": true, "content": {"application/json": {"schema": body}}},
        "responses": {
            "2XX": {"description": "It arrived. moot does not read the rest, and has to have this within 10 seconds"},
            "default": {"description": "It did not arrive, and comes again"},
        },
    })
}

/// Every answer has the number of its request in this header.
const NUMBER: &str = "x-request-id";

/// Says so in each of these answers, but for the ones that only point to another place.
fn number(answers: Option<&mut Value>) {
    let all = answers.and_then(Value::as_object_mut).into_iter().flat_map(Map::values_mut);
    for answer in all.filter_map(Value::as_object_mut).filter(|answer| !answer.contains_key("$ref")) {
        let headers = answer.entry("headers").or_insert_with(|| json!({}));
        headers[NUMBER] = json!({"$ref": format!("#/components/headers/{NUMBER}")});
    }
}

/// The document, and the names of types whose input and output shapes differ.
fn build() -> (Value, Vec<String>) {
    // An input may leave out a field with a default; an output always has it. So: one generator each.
    let (mut input, mut output) = (generator(Contract::Deserialize), generator(Contract::Serialize));
    let error = output.subschema_for::<ErrorBody>();
    // The web app needs its type by name.
    output.subschema_for::<Event>();
    let (mut paths, mut responses) = (Map::new(), Map::new());
    let mut call =
        |id: &str, summary: &str, scope, who, (takes, gives): (Shape, Shape), more: Value, codes: &[ErrorCode]| {
            let mut answers = Map::new();
            let done = json!({"description": "Done", "content": {"application/json": {"schema": gives(&mut output)}}});
            answers.insert("200".into(), done);
            answers.extend(refusals(codes, &error, &mut responses));
            // For a code that a later version has.
            let other = json!({"description": "Not done", "content": {"application/json": {"schema": error}}});
            answers.insert("default".into(), other);
            let mut post = json!({
                "operationId": id,
                "summary": summary,
                "tags": [id.split('.').next()],
                "requestBody": {"required": true, "content": {"application/json": {"schema": takes(&mut input)}}},
                "responses": answers,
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
                    (format!("/{{workspace}}/api/v1/{id}"), json!({"parameters": [at_a_workspace()], "post": post}))
                }
            };
            paths.insert(path, item);
        };
    for op in OPS {
        let (details, mut more) = (op.details(), json!({"x-moot": about(op)}));
        if !details.is_empty() {
            more["description"] = details.into();
        }
        call(op.id, op.summary(), op.scope, op.who, (op.input, op.output), more, &op.errors());
    }
    for step in STEPS {
        // No program needs one: they are here for the pages of moot, whose types come from this document.
        let more = json!({"x-step-of": step.of, "x-moot": {"who": who(step.who), "limit": step.limit().shown()}});
        call(step.id, step.summary(), step.scope, step.who, (step.input, step.output), more, &[]);
    }
    add_routes(&mut paths, &mut output);
    for item in paths.values_mut().filter_map(Value::as_object_mut) {
        item.values_mut().for_each(|way| number(way.get_mut("responses")));
    }
    let mut responses = Value::Object(responses);
    number(Some(&mut responses));
    let webhook = webhook(&mut output);
    let mut schemas = input.take_definitions(true);
    let mut clash = Vec::new();
    for (name, schema) in open(output.take_definitions(true)) {
        if schemas.get(&name).is_some_and(|other| *other != schema) {
            clash.push(name.clone());
        }
        schemas.insert(name, schema);
    }
    let codes = ErrorCode::ALL.map(|code| {
        json!({
            "code": code, "status": code.status(), "exit": code.exit(), "is_for_now": code.is_for_now(), "meaning": code.meaning(),
        })
    });
    let document = json!({
        "openapi": "3.1.0",
        "info": {
            "title": "moot",
            "version": env!("CARGO_PKG_VERSION"),
            "summary": "The API of moot, team chat a small team hosts for itself",
            "description": start(),
            "license": {"name": env!("CARGO_PKG_LICENSE"), "identifier": env!("CARGO_PKG_LICENSE")},
        },
        "servers": [{"url": "/", "description": "The server that this document is from."}],
        "security": [{"token": []}, {"session": []}],
        "paths": paths,
        "webhooks": {"event": {"post": webhook}},
        "x-errors": codes,
        "components": {
            "schemas": schemas,
            "responses": responses,
            "headers": {
                NUMBER: {
                    "description": "The number of this request. With it whoever runs the server finds what happened. The server makes \
                        it: one that you send does not count.",
                    "schema": Number::json_schema(&mut SchemaGenerator::default()),
                },
            },
            "securitySchemes": {
                "token": {
                    "type": "http", "scheme": "bearer",
                    "description": "Each opens one door. For a path with a workspace in it: one made there, `moot_…`. For the others: one \
                        of the server, `moot_server_…`.",
                },
                "session": {
                    "type": "apiKey", "in": "cookie", "name": "moot_session",
                    "description": "For the web app. On plain HTTP with the port of the address behind it, when there is one: \
                        `moot_session_8484`. On HTTPS `__Host-moot_session`.",
                },
                "key": {
                    "type": "apiKey", "in": "query", "name": "key",
                    "description": "In the address that `file.upload` or `file.download` gives. It opens that one file, for 10 minutes.",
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
