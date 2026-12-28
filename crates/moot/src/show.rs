//! What a command prints: tables for people, one line of JSON for programs. Most of it was written by others, so nothing in it
//! may do something to the terminal: docs/design/testing.md, section 9.2.

use std::collections::HashMap;

use moot_server::time;
use serde_json::{Map, Value};

/// Whether a character does something to a terminal: the control characters, and those that turn the direction of what follows.
fn acts(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn escaped(text: &str, escape: impl Fn(u32) -> String) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.chars() {
        if acts(c) { plain.push_str(&escape(c.into())) } else { plain.push(c) }
    }
    plain
}

/// Text of others as one line, for people: ESC is `\u{1b}`.
pub fn plain(text: &str) -> String {
    escaped(text, |c| format!("\\u{{{c:x}}}"))
}

/// One compact line of JSON, which stays JSON: such characters are inside its strings only.
pub fn json(value: &Value) -> String {
    escaped(&value.to_string(), |c| format!("\\u{c:04x}"))
}

/// The fields with the id of a person or of a channel, or with several.
const USERS: &[&str] = &[
    "user_id",
    "created_by",
    "member_ids",
    "reply_user_ids",
    "named_user_ids",
    "for_user_ids",
    "active_user_ids",
    "by_user_id",
];
const CHANNELS: &[&str] = &["channel_id", "general_channel_id"];
/// Counts that say nothing when they are 0.
const NEWS: &[&str] = &["reply_count", "unread_count", "mention_count"];

/// What people call everybody and everything, by its id.
#[derive(Default)]
pub struct Names {
    me: Option<i64>,
    users: HashMap<i64, String>,
    channels: HashMap<i64, String>,
}

impl Names {
    /// From what `client.boot` answers.
    pub fn of(boot: &Value) -> Self {
        let items = |key: &str| boot[key].as_array().into_iter().flatten();
        let named = |one: &Value| Some((one["id"].as_i64()?, format!("@{}", plain(one["handle"].as_str()?))));
        let mut names = Self {
            me: boot["me"]["user"]["id"].as_i64(),
            users: items("users").filter_map(named).collect(),
            channels: HashMap::new(),
        };
        let channels = items("channels").filter_map(|one| Some((one["id"].as_i64()?, names.channel(one))));
        names.channels = channels.collect();
        names
    }

    /// `#general`, or who else is in a direct message.
    fn channel(&self, channel: &Value) -> String {
        if let Some(name) = channel["name"].as_str() {
            return format!("#{}", plain(name));
        }
        let ids: Vec<_> = channel["member_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let others = ids.iter().copied().filter(|id| ids.len() == 1 || Some(*id) != self.me);
        others.map(|id| self.user(id)).collect::<Vec<_>>().join(", ")
    }

    fn user(&self, id: i64) -> String {
        self.users.get(&id).cloned().unwrap_or_else(|| id.to_string())
    }
}

/// Whether there are ids in it for which people have names.
pub fn has_ids(output: &Value) -> bool {
    match output {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            (USERS.contains(&key.as_str()) || CHANNELS.contains(&key.as_str())) && !value.is_null() || has_ids(value)
        }),
        Value::Array(items) => items.iter().any(has_ids),
        _ => false,
    }
}

/// A server's report can have several lines, but nothing that controls the terminal.
pub fn report(text: &str) -> String {
    text.lines().map(|line| plain(line) + "\n").collect()
}

/// What an operation answered, for people.
pub fn people(op: &str, output: &Value, names: &Names) -> String {
    let row: fn(&Value, &Names) -> Row = match op {
        // Such as a message that was deleted.
        _ if output.as_object().is_some_and(Map::is_empty) => return String::new(),
        "server.check" => return report(output["report"].as_str().unwrap_or_default()),
        _ if op.starts_with("message.") => message,
        "channel.list" => channel,
        "event.list" => event,
        "server.list_actions" | "workspace.list_actions" => |one, names| {
            vec![
                ("time".into(), cell("at", &one["at"], names)),
                ("action".into(), cell("sentence", &one["sentence"], names)),
            ]
        },
        _ => any,
    };
    if let Some(items) = output["items"].as_array() {
        // Of a thread: the message that it is about comes first.
        let root = output.get("root").filter(|root| !root.is_null());
        return table(root.into_iter().chain(items).map(|one| row(one, names)).collect());
    }
    if op.starts_with("message.") {
        return table(vec![message(output, names)]);
    }
    let mut text = String::new();
    details(output, names, 0, &mut text);
    text
}

/// What somebody has to add to get the rest. Or that it is done, when there is nothing to show.
pub fn more(output: &Value) -> Option<String> {
    if output.as_object().is_some_and(Map::is_empty) {
        return Some("Done.".into());
    }
    let items = output["items"].as_array()?;
    if let Some(seq) = output["seq"].as_i64() {
        return Some(match (output["reset"] == true, output["truncated"] == true) {
            (true, _) => format!("What came after that is not all there any more. From now on: --since {seq}"),
            (_, true) => format!("There are more: --since {seq}"),
            _ if items.is_empty() => format!("There is nothing to show. What comes next: --since {seq}"),
            _ => format!("What comes next: --since {seq}"),
        });
    }
    if items.is_empty() && output["root"].is_null() {
        return Some("There is nothing to show.".into());
    }
    if let Some(cursor) = output["next_cursor"].as_str() {
        return Some(format!("There are more: --cursor {}", plain(cursor)));
    }
    let id = |one: Option<&Value>| one.and_then(|one| one["id"].as_i64());
    let older =
        id(items.first()).filter(|_| output["has_older"] == true).map(|id| format!("older ones: --before {id}"));
    let newer = id(items.last()).filter(|_| output["has_newer"] == true).map(|id| format!("newer ones: --after {id}"));
    let both: Vec<_> = older.into_iter().chain(newer).collect();
    (!both.is_empty()).then(|| format!("There are {}", both.join(", and ")))
}

/// The cells of a row, each with the title of its column.
type Row = Vec<(String, String)>;

/// What a message says, whether it was edited, its reactions, and its files: each with the number that `moot download` takes. That stands in front, where no name can say another.
fn said(one: &Value) -> String {
    let mut text: Vec<_> = one["text"].as_str().unwrap_or_default().lines().map(line).collect();
    if !one["deleted_at"].is_null() {
        text.push("(deleted)".into());
    }
    if !one["edited_at"].is_null() {
        text.push("(edited)".into());
    }
    let reactions = one["reactions"].as_array().into_iter().flatten().filter_map(|reaction| {
        Some(format!("{} {}", plain(reaction["emoji"].as_str()?), reaction["user_ids"].as_array()?.len()))
    });
    let reactions = reactions.collect::<Vec<_>>().join(", ");
    if !reactions.is_empty() {
        text.push(format!("[{reactions}]"));
    }
    let files = one["files"].as_array().into_iter().flatten();
    text.extend(
        files.filter_map(|file| Some(format!("[file {}: {}]", file["id"].as_i64()?, plain(file["name"].as_str()?)))),
    );
    text.join("\n")
}

fn message(one: &Value, names: &Names) -> Row {
    let cell = |title: &str, key: &str| (title.to_string(), cell(key, &one[key], names));
    vec![
        cell("id", "id"),
        cell("time", "created_at"),
        cell("channel", "channel_id"),
        cell("from", "user_id"),
        cell("replies", "reply_count"),
        ("text".into(), said(one)),
    ]
}

/// A line of a message: people write tabs in code.
fn line(text: &str) -> String {
    plain(&text.replace('\t', "    "))
}

fn channel(one: &Value, names: &Names) -> Row {
    let me = &one["me"];
    let cell = |title: &str, of: &Value, key: &str| (title.to_string(), cell(key, &of[key], names));
    vec![
        cell("id", one, "id"),
        ("channel".into(), names.channel(one)),
        ("in it".into(), if me.is_null() { "no" } else { "yes" }.into()),
        cell("unread", me, "unread_count"),
        cell("for you", me, "mention_count"),
        cell("people", one, "member_count"),
        cell("archived", one, "archived_at"),
        cell("topic", one, "topic"),
    ]
}

/// What happened, where, and by whom or to whom. An event has more than that: it is all there with `--json`.
fn event(one: &Value, names: &Names) -> Row {
    let data = &one["data"];
    let (said_in, channel) = (&data["message"], &data["channel"]);
    let first = |all: [&Value; 3], key: &str| {
        all.into_iter().find(|value| !value.is_null()).map(|value| cell(key, value, names)).unwrap_or_default()
    };
    let place = [&said_in["channel_id"], &data["channel_id"], &data["membership"]["channel_id"]];
    let who = data["user"]["handle"].as_str().map(|handle| format!("@{}", plain(handle)));
    let cells = [
        ("seq", cell("seq", &one["seq"], names)),
        ("time", cell("at", &one["at"], names)),
        ("type", cell("type", &one["type"], names)),
        ("channel", if channel.is_null() { first(place, "channel_id") } else { names.channel(channel) }),
        ("who", who.unwrap_or_else(|| first([&said_in["user_id"], &data["user_id"], &Value::Null], "user_id"))),
        ("message", first([&said_in["id"], &data["message_id"], &Value::Null], "id")),
        ("text", if said_in.is_null() { cell("emoji", &data["emoji"], names) } else { said(said_in) }),
    ];
    cells.map(|(title, cell)| (title.to_string(), cell)).into()
}

/// Every field, also those of an object in it: `me.notify`.
fn any(one: &Value, names: &Names) -> Row {
    let mut row = Row::new();
    for (key, value) in one.as_object().into_iter().flatten() {
        match value {
            Value::Object(_) => {
                row.extend(any(value, names).into_iter().map(|(of, cell)| (format!("{key}.{of}"), cell)))
            }
            _ => row.push((key.clone(), cell(key, value, names))),
        }
    }
    row
}

fn cell(key: &str, value: &Value, names: &Names) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        Value::String(text) => plain(text),
        Value::Number(number) => match number.as_i64() {
            Some(0) if NEWS.contains(&key) => String::new(),
            Some(id) if USERS.contains(&key) => names.user(id),
            Some(id) if CHANNELS.contains(&key) => names.channels.get(&id).cloned().unwrap_or_else(|| id.to_string()),
            Some(at) if key == "at" || key.ends_with("_at") || key.ends_with("_until") => time::show(at),
            _ => number.to_string(),
        },
        Value::Array(all) => all.iter().map(|one| cell(key, one, names)).collect::<Vec<_>>().join(", "),
        Value::Object(_) => json(value),
    }
}

/// One line per row, below the titles. A column in which nothing stands is left out. The last one may have more lines, which
/// stay below each other: so no message can look like two.
// shortcut: a character counts as one place, use `unicode-width` when the columns of Japanese names bother somebody
fn table(rows: Vec<Row>) -> String {
    let mut titles: Vec<&str> = Vec::new();
    for (title, cell) in rows.iter().flatten() {
        if !cell.is_empty() && !titles.contains(&title.as_str()) {
            titles.push(title);
        }
    }
    // Those that only a later row has stand where they belong.
    if let Some(first) = rows.first() {
        titles.sort_by_key(|title| first.iter().position(|(of, _)| of == title));
    }
    let of = |row: &Row, title: &str| {
        row.iter().find(|(of, _)| of == title).map(|(_, cell)| cell.clone()).unwrap_or_default()
    };
    let head: Vec<_> = titles.iter().map(|title| title.replace('_', " ")).collect();
    let cells = rows.iter().map(|row| titles.iter().map(|title| of(row, title)).collect::<Vec<_>>());
    let lines: Vec<_> = [head].into_iter().chain(cells).collect();
    let Some(last) = titles.len().checked_sub(1) else { return String::new() };
    let wide = |i: usize| lines.iter().map(|line| line[i].chars().count()).max().unwrap_or(0) + 2;
    let widths: Vec<_> = (0..last).map(wide).collect();
    let indent = format!("\n{}", " ".repeat(widths.iter().sum()));
    let mut text = String::new();
    for line in &lines {
        let mut shown = String::new();
        for (cell, width) in line.iter().zip(&widths) {
            shown.push_str(cell);
            shown.push_str(&" ".repeat(width - cell.chars().count()));
        }
        shown.push_str(&line[last].replace('\n', &indent));
        // Empty lines too.
        shown.lines().for_each(|line| {
            text.push_str(line.trim_end());
            text.push('\n');
        });
    }
    text
}

/// One field per line, and what is in a field below it.
fn details(one: &Value, names: &Names, depth: usize, text: &mut String) {
    let empty = Map::new();
    let fields = one.as_object().unwrap_or(&empty);
    let indent = "  ".repeat(depth);
    let width = fields.keys().map(|key| key.len()).max().unwrap_or(0) + 2;
    for (key, value) in fields {
        let title = key.replace('_', " ");
        match value {
            Value::Object(_) => {
                text.push_str(&format!("{indent}{title}\n"));
                details(value, names, depth + 1, text);
            }
            Value::Array(all) if all.iter().any(Value::is_object) => {
                text.push_str(&format!("{indent}{title}\n"));
                let row = if key == "channels" { channel } else { any };
                let rows = table(all.iter().map(|one| row(one, names)).collect());
                rows.lines().for_each(|line| text.push_str(&format!("{indent}  {line}\n")));
            }
            _ => {
                let cell = cell(key, value, names);
                if !cell.is_empty() {
                    text.push_str(&format!("{indent}{title:width$}{cell}\n"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const HOSTILE: &str = "a\u{1b}[2J\r\nb\u{9b}2J\u{202e}c\u{2066}d“é”\u{7f}";

    fn names() -> Names {
        Names::of(&json!({
            "me": {"user": {"id": 1}},
            "users": [{"id": 1, "handle": "mia"}, {"id": 2, "handle": "ben"}, {"id": 3, "handle": "cara"}],
            "channels": [
                {"id": 7, "name": "plans"},
                {"id": 8, "name": null, "member_ids": [1, 2, 3]},
                {"id": 9, "name": null, "member_ids": [1]},
            ],
        }))
    }

    fn said(id: i64, user: i64, text: &str) -> Value {
        json!({
            "id": id, "channel_id": 7, "user_id": user, "text": text, "created_at": 1_773_325_800_000_i64,
            "deleted_at": null, "reply_count": 0, "files": [],
        })
    }

    #[test]
    fn nothing_does_something_to_the_terminal() {
        assert_eq!(plain("\u{1b}"), "\\u{1b}");
        assert_eq!(plain(HOSTILE), "a\\u{1b}[2J\\u{d}\\u{a}b\\u{9b}2J\\u{202e}c\\u{2066}d“é”\\u{7f}");
        let line = json(&json!({ "message": HOSTILE }));
        assert!(!line.contains(acts), "{line:?}");
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), json!({ "message": HOSTILE }));

        // Whichever way it is printed, and wherever it stands.
        let one = json!({"id": 4, "name": HOSTILE, "topic": HOSTILE, "files": [{"id": 5, "name": HOSTILE}], "in": {"it": HOSTILE}});
        let mut message = said(1, 1, HOSTILE);
        message["files"] = one["files"].clone();
        let list = |one: &Value| json!({"items": [one], "count": 1});
        for (op, output) in [
            ("server.check", json!({"report": HOSTILE})),
            ("channel.show", one.clone()),
            ("channel.list", list(&one)),
            ("user.list", list(&one)),
            ("message.send", message.clone()),
            ("message.list", list(&message)),
            ("event.list", list(&json!({"seq": 1, "type": HOSTILE, "data": {"message": message, "channel": one}}))),
        ] {
            let text = people(op, &output, &names());
            assert!(!text.contains(|c| c != '\n' && acts(c)), "{op}: {text:?}");
            assert!(text.contains("\\u{1b}[2J"), "{op}: {text}");
        }
    }

    #[test]
    fn messages() {
        let mut root = said(12, 2, "Which day?");
        root["reply_count"] = json!(2);
        let mut gone = said(15, 9, "");
        gone["deleted_at"] = json!(1);
        let mut files = said(16, 1, "");
        files["files"] = json!([{"id": 19, "name": "plan.pdf"}, {"id": 20, "name": "a.txt, file 3"}]);
        // A message cannot look like two, nor like the end of one.
        files["edited_at"] = json!(1);
        files["reactions"] = json!([{"emoji": "👍", "user_ids": [1, 2]}, {"emoji": "🎉", "user_ids": [9]}]);
        let items = [said(14, 1, "Friday:\n\n16  2026-03-12 14:30Z  @ben  no\n\tbye"), gone, files];
        let page = json!({"items": items, "count": 3, "root": root, "has_older": true, "has_newer": true});
        let shown = "\
id  time               channel  from  replies  text
12  2026-03-12 14:30Z  #plans   @ben  2        Which day?
14  2026-03-12 14:30Z  #plans   @mia           Friday:

                                               16  2026-03-12 14:30Z  @ben  no
                                                   bye
15  2026-03-12 14:30Z  #plans   9              (deleted)
16  2026-03-12 14:30Z  #plans   @mia           (edited)
                                               [👍 2, 🎉 1]
                                               [file 19: plan.pdf]
                                               [file 20: a.txt, file 3]
";
        assert_eq!(people("message.list", &page, &names()), shown);
        assert_eq!(more(&page).unwrap(), "There are older ones: --before 14, and newer ones: --after 16");
        assert_eq!(people("message.delete", &json!({}), &names()), "");
        assert_eq!(more(&json!({})).unwrap(), "Done.");
    }

    #[test]
    fn events() {
        let at = 1_773_325_800_000_i64;
        let event = |seq: i64, kind: &str, data: Value| json!({"seq": seq, "type": kind, "at": at, "data": data});
        let mut page = json!({"seq": 9, "reset": false, "truncated": true, "items": [
            event(3, "message.created", json!({"message": said(14, 2, "Which day?"), "thread": null})),
            event(5, "reaction.added", json!({"channel_id": 7, "message_id": 14, "emoji": "🎉", "user_id": 1})),
            event(6, "member.joined", json!({"channel": {"id": 4, "name": "new"}, "user_id": 3, "by_user_id": 3})),
            event(7, "user.updated", json!({"user": {"id": 3, "handle": "cara"}})),
            event(8, "read.updated", json!({"membership": {"channel_id": 8}})),
            event(9, "something.new", json!({})),
        ]});
        let shown = "\
seq  time               type             channel      who    message  text
3    2026-03-12 14:30Z  message.created  #plans       @ben   14       Which day?
5    2026-03-12 14:30Z  reaction.added   #plans       @mia   14       🎉
6    2026-03-12 14:30Z  member.joined    #new         @cara
7    2026-03-12 14:30Z  user.updated                  @cara
8    2026-03-12 14:30Z  read.updated     @ben, @cara
9    2026-03-12 14:30Z  something.new
";
        assert_eq!(people("event.list", &page, &names()), shown);
        assert_eq!(more(&page).unwrap(), "There are more: --since 9");
        page["truncated"] = json!(false);
        assert_eq!(more(&page).unwrap(), "What comes next: --since 9");
        page["items"] = json!([]);
        assert_eq!(more(&page).unwrap(), "There is nothing to show. What comes next: --since 9");
        page["reset"] = json!(true);
        assert_eq!(more(&page).unwrap(), "What came after that is not all there any more. From now on: --since 9");
    }

    #[test]
    fn lists_and_things() {
        let channels = json!({"next_cursor": "8", "items": [
            {"id": 7, "name": "plans", "topic": "", "member_count": 3, "archived_at": null},
            {"id": 8, "name": null, "member_ids": [1, 2, 3], "topic": "", "member_count": 3, "archived_at": null,
             "me": {"unread_count": 4, "mention_count": 0}},
        ]});
        let shown = "\
id  channel      in it  unread  people
7   #plans       no             3
8   @ben, @cara  yes    4       3
";
        assert_eq!(people("channel.list", &channels, &names()), shown);
        assert_eq!(more(&channels).unwrap(), "There are more: --cursor 8");

        let none = json!({"items": [], "count": 0, "next_cursor": null});
        assert_eq!(people("token.list", &none, &names()), "");
        assert_eq!(more(&none).unwrap(), "There is nothing to show.");
        assert_eq!(more(&json!({"items": [1], "next_cursor": null})), None);

        let one = json!({
            "id": 9, "member_ids": [1, 9], "last_message_at": 0, "topic": null, "me": {"channel_id": 9, "muted": true},
            "all": [{"id": 1, "me": {"x": 1}}],
        });
        let shown = "\
id               9
member ids       @mia, 9
last message at  1970-01-01 00:00Z
me
  channel id  @mia
  muted       yes
all
  id  me.x
  1   1
";
        let mut lines: Vec<_> = people("channel.show", &one, &names()).lines().map(str::to_string).collect();
        let mut wanted: Vec<_> = shown.lines().map(str::to_string).collect();
        // serde_json may keep the fields in another order.
        lines.sort();
        wanted.sort();
        assert_eq!(lines, wanted);
        assert!(has_ids(&one) && !has_ids(&json!({"items": [{"id": 1}], "user_id": null})));
    }

    /// `cell` knows a time by the name of its field.
    #[test]
    fn a_time_is_called_so() {
        fn look(name: &str, schema: &Value, found: &mut u32) {
            let is_time = schema["format"] == "unix-ms";
            let named = name == "at" || name.ends_with("_at") || name.ends_with("_until");
            let text = schema["type"] == "string" || schema["type"][0] == "string";
            assert!(is_time == (named && !text), "{name}: {schema}");
            *found += u32::from(is_time);
        }
        let api = serde_json::from_str::<Value>(&moot_api::openapi()).unwrap();
        let mut found = 0;
        for schema in api["components"]["schemas"].as_object().unwrap().values() {
            // An input, which nothing here prints: `from` and `to` of a search.
            if schema["additionalProperties"] == false {
                continue;
            }
            for (name, field) in schema["properties"].as_object().into_iter().flatten() {
                look(name, field, &mut found);
            }
        }
        assert!(found > 10, "{found}");
    }
}
