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
    /// The id of an upload, or the path of a file, that is uploaded first.
    Upload,
    List(Box<Shape>),
}

/// `None`: it cannot be typed on a command line, so an operation cannot have such a field.
fn shape(schema: &Value) -> Option<Shape> {
    let (mut types, mut choices) = (Vec::new(), Vec::new());
    collect(schema, &mut types, &mut choices);
    types.retain(|kind| *kind != "null");
    types.sort_unstable();
    types.dedup();
    let is_upload = schema["format"] == "upload";
    Some(match types.as_slice() {
        ["integer"] if is_upload => Shape::Upload,
        ["array"] if is_upload => Shape::List(Box::new(Shape::Upload)),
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
pub fn flag(field: &str) -> String {
    match field.strip_suffix("_ids") {
        Some(one) => format!("{}s", kebab(one)),
        None => kebab(field.strip_suffix("_id").unwrap_or(field)),
    }
}

/// What stands in `< >`: the kind of thing.
fn kind(field: &str) -> String {
    match field {
        "text" | "topic" | "status" | "nonce" | "cursor" => "text".into(),
        "limit" | "days" | "max_uses" | "manage_days" | "width" | "height" => "n".into(),
        "content" => "base64".into(),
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

/// What the help says of a field: its text, what only a terminal has, and the bounds. `op`: the id of the operation.
fn help(op: &str, field: &str, schema: &Value) -> String {
    let text = schema["description"].as_str().unwrap_or_default().replace('\n', " ");
    let here = match (op, field) {
        (_, "text") => ". - reads it from stdin",
        (_, "nonce") => " [default here: a random one]",
        ("file.upload", "name") => ". Here: its path on this computer",
        ("file.upload", "content") => ". Not needed here: moot sends the file",
        ("file.upload", "type") => ". moot takes it from the ending of the name",
        _ if schema["format"] == "upload" => ". Or a path on this computer",
        _ => "",
    };
    format!("{text}{here}{}", bounds(schema).unwrap_or_default())
}

/// The details of an operation, with what only a terminal has.
pub fn details(op: &Op) -> String {
    let hint = match op.id {
        "client.boot" => Some("To see only who you are, use moot whoami."),
        "event.list" => Some("To follow along, use moot watch."),
        "file.upload" => Some("moot sends the file there itself."),
        "file.download" => Some(
            "moot never writes over a file that is there. Its name was given by somebody else, so a program has to say where to save it, and under which name.",
        ),
        _ => None,
    };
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

/// The fields that take an upload, so a path too.
pub fn uploads(input: &Map<String, Value>) -> Vec<String> {
    let is_one = |shape: &Shape| match shape {
        Shape::List(one) => **one == Shape::Upload,
        one => *one == Shape::Upload,
    };
    fields(input).filter(|(.., shape)| is_one(shape)).map(|(name, ..)| name.clone()).collect()
}

pub fn whole_number(typed: &str) -> Result<i64, &'static str> {
    typed.parse().map_err(|_| "that is no whole number")
}

/// `17` is an id, and anything else is a path. `many`: `17,18` are two of them, as an error of `moot send` writes them.
fn upload(typed: &str, many: bool) -> Result<Value, String> {
    let is_id = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let id = |part: &str| part.parse::<i64>().map(Value::from).map_err(|_| format!("no file has the number {part}"));
    match typed {
        "" => Err("say which file".into()),
        one if is_id(one) => id(one),
        all if many && all.split(',').all(is_id) => all.split(',').map(id).collect(),
        path => Ok(path.into()),
    }
}

/// The arguments of the operation with this id. The ones in `positional` have a place, in that order.
pub fn from_schema(op: &str, input: &Map<String, Value>, positional: &[&str]) -> Vec<Arg> {
    let is_required =
        |name: &str| input.get("required").and_then(Value::as_array).is_some_and(|r| r.iter().any(|n| n == name));
    let one = |(name, schema, shape): (&String, &Value, Shape)| {
        let place = positional.iter().position(|p| p == name);
        let arg = Arg::new(name.clone()).required(is_required(name)).help(help(op, name, schema));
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
            (Shape::Int, _) => arg.value_name(kind(name)).value_parser(|s: &str| whole_number(s).map(Value::from)),
            (Shape::Upload, _) => arg.value_name(kind(name)).value_parser(move |s: &str| upload(s, many)),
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
            // One of these in 64 begins with a dash, and moot itself wrote the command that has it.
            None => arg.long(flag(name)).allow_hyphen_values(name == "question"),
        }
    };
    fields(input).map(one).collect()
}

/// What was typed, as the input of the operation. A field that was not typed is left out.
pub fn to_input(input: &Map<String, Value>, positional: &[&str], args: &ArgMatches) -> Value {
    let typed = |(name, _, shape): (&String, &Value, Shape)| {
        let value = match shape {
            Shape::Bool if !positional.contains(&name.as_str()) => args.get_flag(name).then_some(Value::Bool(true)),
            // `--files 17,18` is a list itself.
            Shape::List(_) => args.get_many::<Value>(name).map(|all| {
                all.flat_map(|one| one.as_array().map_or(std::slice::from_ref(one), Vec::as_slice)).cloned().collect()
            }),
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
                "file_ids": {"type": "array", "items": {"type": "integer", "format": "int64"}, "format": "upload", "default": []},
                "avatar_id": {"type": ["integer", "null"], "format": "upload"},
            },
            "required": ["channel", "text"],
            "additionalProperties": false,
        });
        serde_json::from_value(schema).unwrap()
    }

    fn parse(typed: &[&str]) -> Result<Value, clap::Error> {
        let command = Command::new("x").no_binary_name(true).args(from_schema("x", &schema(), &["text"]));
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
    fn a_question_can_begin_with_a_dash() {
        let input = json!({"properties": {"question": {"type": "string"}}}).as_object().cloned().unwrap();
        let command = Command::new("t").no_binary_name(true).args(from_schema("t", &input, &[]));
        let typed = command.try_get_matches_from(["--question", "-Bx"]).unwrap();
        assert_eq!(to_input(&input, &[], &typed), json!({"question": "-Bx"}));
    }

    /// contract.md, section 1: digits are an id, and anything else is a path.
    #[test]
    fn an_upload_is_an_id_or_a_path() {
        for (typed, input) in [
            ("--files 17 --files plan.pdf", json!({"file_ids": [17, "plan.pdf"]})),
            ("--files 17,18 --files 3", json!({"file_ids": [17, 18, 3]})),
            ("--files ./12 --files 12a --files 1,b", json!({"file_ids": ["./12", "12a", "1,b"]})),
            ("--avatar 17", json!({"avatar_id": 17})),
            ("--avatar sanne.png", json!({"avatar_id": "sanne.png"})),
            ("--avatar 1,2", json!({"avatar_id": "1,2"})),
        ] {
            let typed = format!("--channel 7 hi {typed}");
            let mut got = parse(&typed.split(' ').collect::<Vec<_>>()).unwrap();
            got.as_object_mut().unwrap().retain(|name, _| input.get(name).is_some());
            assert_eq!(got, input, "{typed}");
        }
        for wrong in ["99999999999999999999", ""] {
            assert!(parse(&["--channel", "7", "hi", "--files", wrong]).is_err(), "{wrong}");
        }
        assert_eq!(uploads(&schema()), ["file_ids", "avatar_id"]);
    }

    #[test]
    fn what_has_a_place_and_what_has_many_words() {
        let schema = json!({"type": "object", "properties": {"query": {"type": "string"}, "on": {"type": "boolean"}}});
        let schema: Map<String, Value> = serde_json::from_value(schema).unwrap();
        for (places, typed, input) in [
            (&["query"][..], "summer fair --on", json!({"query": "summer fair", "on": true})),
            (&["on", "query"], "no summer", json!({"query": "summer", "on": false})),
        ] {
            let command = Command::new("x").no_binary_name(true).args(from_schema("x", &schema, places));
            let typed = command.try_get_matches_from(typed.split(' ')).unwrap();
            assert_eq!(to_input(&schema, places, &typed), input);
        }
    }

    #[test]
    fn the_help_has_the_bounds_and_what_a_terminal_has() {
        let help = Command::new("x").args(from_schema("x", &schema(), &["text"])).render_help().to_string();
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
