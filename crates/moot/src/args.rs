//! An operation on the command line: a place or a flag for each field of its JSON Schema, and what only a terminal adds to its
//! texts. contract.md, section 1, "The texts" and "On the command line".

use std::convert::Infallible;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Arg, ArgAction, ArgMatches};
use moot_api::{Op, Scope, Who};
use serde_json::{Map, Value};

/// How a field is typed.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    /// Also an id-or-name, and a moment: the server takes them as text.
    Text,
    Int,
    Bool,
    Choice(Vec<String>),
    List(Box<Shape>),
}

/// `None`: it cannot be typed on a command line, so an operation cannot have such a field.
fn shape(schema: &Value) -> Option<Shape> {
    let (mut types, mut choices) = (Vec::new(), Vec::new());
    collect(schema, &mut types, &mut choices);
    types.retain(|kind| *kind != "null");
    types.sort_unstable();
    types.dedup();
    Some(match types.as_slice() {
        ["string"] if !choices.is_empty() => Shape::Choice(choices),
        ["string"] | ["integer", "string"] => Shape::Text,
        ["integer"] => Shape::Int,
        ["boolean"] => Shape::Bool,
        ["array"] => match shape(&schema["items"])? {
            one @ (Shape::Text | Shape::Int | Shape::Choice(_)) => Shape::List(Box::new(one)),
            _ => return None,
        },
        _ => return None,
    })
}

/// The types and the enum values in a schema, through `anyOf`: that is how schemars writes an `Option<Enum>`.
fn collect<'a>(schema: &'a Value, types: &mut Vec<&'a str>, choices: &mut Vec<String>) {
    let texts = |name: &str| schema[name].as_array().into_iter().flatten().filter_map(Value::as_str);
    types.extend(schema["type"].as_str());
    types.extend(texts("type"));
    choices.extend(texts("enum").map(str::to_string));
    schema["anyOf"].as_array().into_iter().flatten().for_each(|part| collect(part, types, choices));
}

/// `list_members` is `list-members`.
pub fn kebab(name: &str) -> String {
    name.replace('_', "-")
}

/// A flag is its field without `_id` or `_ids`: `thread_id` is `--thread`, `file_ids` is `--files`.
fn flag(field: &str) -> String {
    match field.strip_suffix("_ids") {
        Some(one) => format!("{}s", kebab(one)),
        None => kebab(field.strip_suffix("_id").unwrap_or(field)),
    }
}

/// What stands in `< >`: the kind of thing.
fn kind(field: &str) -> String {
    match field {
        "text" | "topic" | "status" | "nonce" | "cursor" => "text".into(),
        "limit" | "days" | "max_uses" => "n".into(),
        "thread_id" | "before" | "after" | "around" => "message-id".into(),
        "file_ids" | "avatar_id" => "file".into(),
        "author" | "users" => "user".into(),
        "from" | "to" => "time".into(),
        "endpoint" => "url".into(),
        "since" => "seq".into(),
        "query" => "words".into(),
        _ => kebab(field),
    }
}

/// `[default: 50, at most 200]`, from the schema.
fn bounds(schema: &Value) -> Option<String> {
    let default = match &schema["default"] {
        Value::Number(n) => Some(format!("default: {n}")),
        Value::String(text) if !text.is_empty() => Some(format!("default: {text}")),
        _ => None,
    };
    let all: Vec<_> = default.into_iter().chain(schema["maximum"].as_u64().map(|n| format!("at most {n}"))).collect();
    (!all.is_empty()).then(|| format!(" [{}]", all.join(", ")))
}

/// What the help says of a field: its text, what only a terminal has, and the bounds.
fn help(field: &str, schema: &Value) -> String {
    let text = schema["description"].as_str().unwrap_or_default().replace('\n', " ");
    let here = match field {
        "text" => ". - reads it from stdin",
        "nonce" => " [default here: a random one]",
        _ => "",
    };
    format!("{text}{here}{}", bounds(schema).unwrap_or_default())
}

/// The details of an operation, with what only a terminal has.
pub fn details(op: &Op) -> String {
    let hint = (op.id == "event.list").then_some("To follow along, use moot watch.");
    let where_to = "This asks the server and not a workspace. Sign in to it with moot login https://chat.example.com.";
    let of_the_server = (op.scope == Scope::Server && op.who != Who::Anyone).then_some(where_to);
    let own = op.details();
    let all = [Some(own.as_str()).filter(|own| !own.is_empty()), hint, of_the_server];
    all.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Each field that can be typed: its name, its schema and its shape.
fn fields(input: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value, Shape)> {
    let all = input.get("properties").and_then(Value::as_object).into_iter().flatten();
    all.filter_map(|(name, schema)| Some((name, schema, shape(schema)?)))
}

/// The arguments of an operation. The ones in `positional` have a place, in that order.
pub fn from_schema(input: &Map<String, Value>, positional: &[&str]) -> Vec<Arg> {
    let is_required =
        |name: &str| input.get("required").and_then(Value::as_array).is_some_and(|r| r.iter().any(|n| n == name));
    let one = |(name, schema, shape): (&String, &Value, Shape)| {
        let place = positional.iter().position(|p| p == name);
        let arg = Arg::new(name.clone()).required(is_required(name)).help(help(name, schema));
        let (shape, many) = match shape {
            Shape::List(one) => (*one, true),
            // Words, and nobody has to put them in quotes.
            Shape::Text if name == "query" => (Shape::Text, true),
            one => (one, false),
        };
        let arg = match (shape, place) {
            (Shape::Bool, None) => arg.action(ArgAction::SetTrue),
            (Shape::Bool, Some(_)) => arg
                .value_name("yes|no")
                .hide_possible_values(true)
                .value_parser(PossibleValuesParser::new(["yes", "no"]).map(|yes| Value::from(yes == "yes"))),
            (Shape::Int, _) => arg.value_name(kind(name)).value_parser(|s: &str| s.parse::<i64>().map(Value::from)),
            (Shape::Choice(values), _) => arg
                .value_name(values.join("|"))
                .hide_possible_values(true)
                .value_parser(PossibleValuesParser::new(values).map(Value::from)),
            _ => arg.value_name(kind(name)).value_parser(|s: &str| Ok::<_, Infallible>(Value::from(s))),
        };
        match place {
            Some(i) if many => arg.index(i + 1).num_args(1..).action(ArgAction::Append),
            Some(i) => arg.index(i + 1),
            None if many => arg.long(flag(name)).action(ArgAction::Append),
            None => arg.long(flag(name)),
        }
    };
    fields(input).map(one).collect()
}

/// What was typed, as the input of the operation. A field that was not typed is left out.
pub fn to_input(input: &Map<String, Value>, positional: &[&str], args: &ArgMatches) -> Value {
    let typed = |(name, _, shape): (&String, &Value, Shape)| {
        let value = match shape {
            Shape::Bool if !positional.contains(&name.as_str()) => args.get_flag(name).then_some(Value::Bool(true)),
            Shape::List(_) => args.get_many::<Value>(name).map(|all| all.cloned().collect()),
            // One, or the words of what `moot search` looks for.
            Shape::Text => args
                .get_many::<Value>(name)
                .map(|all| all.filter_map(Value::as_str).collect::<Vec<_>>().join(" ").into()),
            _ => args.get_one::<Value>(name).cloned(),
        };
        Some((name.clone(), value?))
    };
    fields(input).filter_map(typed).collect::<Map<_, _>>().into()
}

#[cfg(test)]
mod tests {
    use clap::Command;
    use serde_json::json;

    use super::*;

    /// Every kind of field, as schemars writes it.
    fn schema() -> Map<String, Value> {
        let schema = json!({
            "type": "object",
            "properties": {
                "channel": {"anyOf": [{"type": "integer", "format": "int64"}, {"type": "string"}], "description": "A channel"},
                "text": {"type": "string", "description": "Markdown,\nas you type it"},
                "limit": {"type": "integer", "format": "uint32", "minimum": 1, "maximum": 1000, "default": 200, "description": "How many"},
                "thread_id": {"type": ["integer", "null"], "format": "int64"},
                "from": {"anyOf": [{"type": "integer", "format": "unix-ms"}, {"type": "string"}, {"type": "null"}]},
                "notify_level": {"anyOf": [{"type": "string", "enum": ["all", "none"]}, {"type": "null"}]},
                "private": {"type": "boolean", "default": false},
                "file_ids": {"type": "array", "items": {"type": "integer", "format": "int64"}, "default": []},
            },
            "required": ["channel", "text"],
            "additionalProperties": false,
        });
        serde_json::from_value(schema).unwrap()
    }

    fn parse(typed: &[&str]) -> Result<Value, clap::Error> {
        let command = Command::new("x").no_binary_name(true).args(from_schema(&schema(), &["text"]));
        Ok(to_input(&schema(), &["text"], &command.try_get_matches_from(typed)?))
    }

    #[test]
    fn what_is_typed_becomes_the_input() {
        let few = parse(&["--channel", "#general", "hi there"]).unwrap();
        assert_eq!(few, json!({"channel": "#general", "text": "hi there"}));

        let typed = "--channel 7 --limit 5 --thread 9 --from 3d --notify-level all --private --files 1 --files 2 hi";
        let all = parse(&typed.split(' ').collect::<Vec<_>>()).unwrap();
        let input = json!({
            "channel": "7", "text": "hi", "limit": 5, "thread_id": 9, "from": "3d", "notify_level": "all", "private": true,
            "file_ids": [1, 2],
        });
        assert_eq!(all, input);

        for wrong in [
            "hi",
            "--channel 7",
            "--channel 7 --limit x hi",
            "--channel 7 --notify-level loud hi",
            "--channel 7 --thred 1 hi",
            "--channel 7 --thread-id 1 hi",
        ] {
            assert!(parse(&wrong.split(' ').collect::<Vec<_>>()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_has_a_place_and_what_has_many_words() {
        let schema = json!({"type": "object", "properties": {"query": {"type": "string"}, "on": {"type": "boolean"}}});
        let schema: Map<String, Value> = serde_json::from_value(schema).unwrap();
        for (places, typed, input) in [
            (&["query"][..], "summer fair --on", json!({"query": "summer fair", "on": true})),
            (&["on", "query"], "no summer", json!({"query": "summer", "on": false})),
        ] {
            let command = Command::new("x").no_binary_name(true).args(from_schema(&schema, places));
            let typed = command.try_get_matches_from(typed.split(' ')).unwrap();
            assert_eq!(to_input(&schema, places, &typed), input);
        }
    }

    #[test]
    fn the_help_has_the_bounds_and_what_a_terminal_has() {
        let help = Command::new("x").args(from_schema(&schema(), &["text"])).render_help().to_string();
        for line in ["<text>  Markdown, as you type it. - reads it from stdin", "How many [default: 200, at most 1000]"]
        {
            assert!(help.contains(line), "{help}");
        }
        for typed in ["--thread <message-id>", "--files <file>", "--notify-level <all|none>", "--from <time>"] {
            assert!(help.contains(typed), "{help}");
        }
    }

    #[test]
    fn what_cannot_be_typed_has_no_shape() {
        for schema in [json!({"type": "array", "items": {"type": "object"}}), json!({"type": "object"})] {
            assert_eq!(shape(&schema), None);
        }
    }
}
