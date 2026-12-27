//! An operation's input on the command line: a flag or a place for each field of its JSON Schema.

use std::convert::Infallible;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Arg, ArgAction, ArgMatches};
use moot_server::Clock;
use serde_json::{Map, Value};

use crate::time;

/// How a field is typed.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    /// Also an id-or-name: the server takes both as text.
    Text,
    Int,
    /// A date, how long ago, or the number itself.
    Time,
    Bool,
    Choice(Vec<String>),
    List(Box<Shape>),
    /// An object, as JSON.
    Json,
}

/// `None`: it cannot be typed on a command line, so an operation cannot have such a field.
fn shape(schema: &Value) -> Option<Shape> {
    if schema["format"] == "unix-ms" {
        return Some(Shape::Time);
    }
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
        ["object"] => Shape::Json,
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

/// `max_uses` is `--max-uses`.
pub fn kebab(name: &str) -> String {
    name.replace('_', "-")
}

/// Each field that can be typed: its name, its schema and its shape.
fn fields(input: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value, Shape)> {
    let all = input.get("properties").and_then(Value::as_object).into_iter().flatten();
    all.filter_map(|(name, schema)| Some((name, schema, shape(schema)?)))
}

/// The arguments of an operation. The ones in `positional` are typed without a flag, in that order.
pub fn from_schema(input: &Map<String, Value>, positional: &[&str]) -> Vec<Arg> {
    let is_required =
        |name: &str| input.get("required").and_then(Value::as_array).is_some_and(|r| r.iter().any(|n| n == name));
    let one = |(name, schema, shape): (&String, &Value, Shape)| {
        let mut arg = Arg::new(name.clone()).required(is_required(name));
        if let Some(help) = schema["description"].as_str() {
            let forms = match (&shape, schema["maximum"].as_i64()) {
                (Shape::Time, _) => " (2026-03-12, 3d, 12h)".into(),
                (_, Some(most)) => format!(" [at most {most}]"),
                _ => String::new(),
            };
            arg = arg.help(format!("{}{forms}", help.replace('\n', " ")));
        }
        let (shape, many) = match shape {
            Shape::List(one) => (*one, true),
            one => (one, false),
        };
        arg = match shape {
            Shape::Bool => arg.action(ArgAction::SetTrue),
            Shape::Int => arg.value_parser(|s: &str| s.parse::<i64>().map(Value::from)),
            Shape::Time => arg.value_parser(|s: &str| time::parse(s, Clock::default().now().0).map(Value::from)),
            Shape::Choice(values) => arg.value_parser(PossibleValuesParser::new(values).map(Value::from)),
            Shape::Json => arg.value_parser(|s: &str| {
                serde_json::from_str::<Map<_, _>>(s).map(Value::from).map_err(|_| "write it as a JSON object")
            }),
            Shape::Text | Shape::List(_) => arg.value_parser(|s: &str| Ok::<_, Infallible>(Value::from(s))),
        };
        if many {
            arg = arg.action(ArgAction::Append);
        }
        match positional.iter().position(|p| p == name) {
            Some(i) if many => arg.index(i + 1).num_args(1..),
            Some(i) => arg.index(i + 1),
            None => arg.long(kebab(name)).value_name(kebab(name)),
        }
    };
    fields(input).map(one).collect()
}

/// What was typed, as the input of the operation. A field that was not typed is left out.
pub fn to_input(input: &Map<String, Value>, args: &ArgMatches) -> Value {
    let typed = |(name, _, shape): (&String, &Value, Shape)| {
        let value = match shape {
            Shape::Bool => args.get_flag(name).then_some(Value::Bool(true)),
            Shape::List(_) => args.get_many::<Value>(name).map(|all| all.cloned().collect()),
            // One, or the words of what `moot find` looks for.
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

    /// Every kind of field, as schemars writes it. The table has none of them yet.
    fn schema() -> Map<String, Value> {
        let schema = json!({
            "type": "object",
            "properties": {
                "channel": {"anyOf": [{"type": "integer", "format": "int64"}, {"type": "string"}]},
                "text": {"type": "string", "description": "Markdown,\nas you type it"},
                "limit": {"type": "integer", "format": "uint32", "minimum": 1, "maximum": 1000, "default": 200, "description": "How many"},
                "thread": {"type": ["integer", "null"], "format": "int64"},
                "from": {"type": ["integer", "null"], "format": "unix-ms", "description": "Only from then on"},
                "notify_level": {"anyOf": [{"type": "string", "enum": ["all", "none"]}, {"type": "null"}]},
                "private": {"type": "boolean", "default": false},
                "credential": {"type": "object", "additionalProperties": true},
                "files": {"type": "array", "items": {"type": "integer", "format": "int64"}, "default": []},
            },
            "required": ["channel", "text"],
            "additionalProperties": false,
        });
        serde_json::from_value(schema).unwrap()
    }

    fn parse(typed: &[&str]) -> Result<Value, clap::Error> {
        let command = Command::new("x").no_binary_name(true).args(from_schema(&schema(), &["text"]));
        Ok(to_input(&schema(), &command.try_get_matches_from(typed)?))
    }

    #[test]
    fn what_is_typed_becomes_the_input() {
        let few = parse(&["--channel", "#general", "hi there"]).unwrap();
        assert_eq!(few, json!({"channel": "#general", "text": "hi there"}));

        let typed = "--channel 7 --limit 5 --thread 9 --from 1970-01-02 --notify-level all --private --credential {\"id\":\"x\"} --files 1 --files 2 hi";
        let all = parse(&typed.split(' ').collect::<Vec<_>>()).unwrap();
        let input = json!({
            "channel": "7", "text": "hi", "limit": 5, "thread": 9, "from": 86_400_000, "notify_level": "all", "private": true, "files": [1, 2],
            "credential": {"id": "x"},
        });
        assert_eq!(all, input);

        for wrong in [
            "hi",
            "--channel 7",
            "--channel 7 --limit x hi",
            "--channel 7 --from yesterday hi",
            "--channel 7 --notify-level loud hi",
            "--channel 7 --thred 1 hi",
            "--channel 7 --credential [1] hi",
            "--channel 7 --credential {id} hi",
        ] {
            assert!(parse(&wrong.split(' ').collect::<Vec<_>>()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_help_says_how_a_time_is_typed_and_how_many_there_can_be() {
        let help = Command::new("x").args(from_schema(&schema(), &["text"])).render_help().to_string();
        assert!(help.contains("Only from then on (2026-03-12, 3d, 12h)"), "{help}");
        assert!(help.contains("How many [at most 1000]"), "{help}");
    }

    #[test]
    fn words_become_one_text() {
        let command = Command::new("x").no_binary_name(true).args(from_schema(&schema(), &["text"]));
        let command = command.mut_arg("text", |text| text.num_args(1..));
        let typed = command.try_get_matches_from(["--channel", "7", "summer", "fair"]).unwrap();
        assert_eq!(to_input(&schema(), &typed), json!({"channel": "7", "text": "summer fair"}));
    }

    #[test]
    fn what_cannot_be_typed_has_no_shape() {
        assert_eq!(shape(&json!({"type": "array", "items": {"type": "object"}})), None);
    }
}
