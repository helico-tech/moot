//! What one version of the document has lost against another: contract.md, section 1, "What stays".

use std::collections::BTreeSet;

use serde_json::{Value, json};

/// Something that a program could count on, and cannot any more.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    /// As the changelog has to name it: `message.send`, `message.send.nonce`, `Channel.topic`, `Channel.kind.dm`.
    pub name: String,
    pub what: String,
    /// Only the pages of moot call a step, so nobody promised that it stays.
    pub is_step: bool,
}

/// Which way something goes. What a program sends has to go on being taken, and what it gets has to go on being there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    Sent,
    Got,
    /// Got too, and it can have been stored by an older version, without a field that came later.
    Stored,
}

struct Compare<'a> {
    old: &'a Value,
    new: &'a Value,
    seen: BTreeSet<(String, String, Way)>,
    found: BTreeSet<Loss>,
}

/// One of the shapes that a schema allows, and its name if it has one.
type Part<'a> = (Option<&'a str>, &'a Value);

/// All shapes that a schema allows, or that together make it, behind every reference.
fn parts<'a>(document: &'a Value, schema: &'a Value, name: Option<&'a str>) -> Vec<Part<'a>> {
    if let Some(name) = schema["$ref"].as_str().and_then(|to| to.rsplit('/').next()) {
        return parts(document, &document["components"]["schemas"][name], Some(name));
    }
    let several = ["anyOf", "oneOf", "allOf"].iter().find_map(|key| schema[*key].as_array());
    match several {
        Some(all) => all.iter().flat_map(|one| parts(document, one, None)).collect(),
        None => vec![(name, schema)],
    }
}

/// `string`, `time`, `null`: whatever it can be. One without a type can be anything.
fn types<'a>(parts: &[Part<'a>]) -> BTreeSet<&'a str> {
    let of = |schema: &'a Value| -> Vec<&'a str> {
        let is_time = schema["format"] == "unix-ms";
        let one = |kind: &'a Value| kind.as_str().map(|kind| if is_time && kind == "integer" { "time" } else { kind });
        match &schema["type"] {
            Value::Array(all) => all.iter().filter_map(one).collect(),
            Value::Null => vec!["anything"],
            kind => one(kind).into_iter().collect(),
        }
    };
    parts.iter().flat_map(|(_, schema)| of(schema)).collect()
}

/// The words of a list of values. `None`: it is no list.
fn values<'a>(parts: &[Part<'a>]) -> Option<BTreeSet<&'a str>> {
    let lists = parts.iter().filter_map(|(_, schema)| schema["enum"].as_array().or(schema["x-values"].as_array()));
    let all: BTreeSet<_> = lists.flatten().filter_map(Value::as_str).collect();
    (!all.is_empty()).then_some(all)
}

/// Whether a program may send any text there, and not only the words of a list. `x-values` closes nothing.
fn takes_any_text(parts: &[Part]) -> bool {
    let is_open = |one: &Value| one.get("enum").is_none() && one.get("const").is_none();
    parts.iter().any(|part| is_open(part.1) && types(&[*part]).contains("string"))
}

/// What can open a call: each way with all that it needs. One that needs nothing is for everybody.
fn ways_in(document: &Value, call: &Value) -> Vec<BTreeSet<String>> {
    let all = call["security"].as_array().or(document["security"].as_array());
    let names = |way: &Value| way.as_object().into_iter().flatten().map(|(name, _)| name.clone()).collect();
    match all {
        Some(all) if !all.is_empty() => all.iter().map(names).collect(),
        _ => vec![BTreeSet::new()],
    }
}

/// `message.created`, for what is an event of that type.
fn event_type(schema: &Value) -> Option<&str> {
    schema["properties"]["type"]["const"].as_str()
}

fn required(schema: &Value) -> BTreeSet<&str> {
    schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// How much is asked, from little to much.
fn rank(word: &Value) -> usize {
    const WHO: [&[&str]; 3] = [&["anyone"], &["account", "member"], &["server_admin", "admin"]];
    const RIGHT: [&[&str]; 5] = [&["read"], &["write"], &["manage"], &["passkey"], &["browser"]];
    let place =
        |list: &[&[&str]]| list.iter().position(|words| word.as_str().is_some_and(|word| words.contains(&word)));
    place(&WHO).or(place(&RIGHT)).unwrap_or_default()
}

impl Compare<'_> {
    fn lost(&mut self, name: impl Into<String>, what: impl Into<String>) {
        self.found.insert(Loss { name: name.into(), what: what.into(), is_step: false });
    }

    /// The two schemas of one place, and what stands in them.
    fn schema(&mut self, at: &str, way: Way, old: &Value, new: &Value) {
        let (all, now) = (self.old, self.new);
        let (old_parts, new_parts) = (parts(all, old, None), parts(now, new, None));

        // In an input `null` is the same as leaving the field out.
        let (mut before, mut after) = (types(&old_parts), types(&new_parts));
        if way == Way::Sent {
            before.remove("null");
            after.remove("null");
        }
        let (has, needs) = if way == Way::Sent { (&after, &before) } else { (&before, &after) };
        if !has.contains("anything") && !needs.is_subset(has) {
            self.lost(at, format!("was {before:?} and is {after:?}"));
        }

        let takes_any = way == Way::Sent && takes_any_text(&new_parts);
        if way == Way::Sent && takes_any_text(&old_parts) && !takes_any && after.contains("string") {
            self.lost(at, "took any text, and takes only the words of a list");
        } else if let Some(words) = values(&old_parts)
            && !takes_any
        {
            for word in words.difference(&values(&new_parts).unwrap_or_default()) {
                self.lost(format!("{at}.{word}"), "is no value there any more");
            }
        }
        if way == Way::Sent {
            let of = |parts: &[Part], schema: &Value, key: &str| {
                schema[key].as_f64().or(parts.iter().find_map(|(_, one)| one[key].as_f64()))
            };
            for (key, is_most) in [
                ("maximum", true),
                ("maxLength", true),
                ("maxItems", true),
                ("minimum", false),
                ("minLength", false),
                ("minItems", false),
            ] {
                let (before, after) = (of(&old_parts, old, key), of(&new_parts, new, key));
                let Some(after) = after else { continue };
                if before.is_none_or(|before| if is_most { after < before } else { after > before }) {
                    self.lost(at, format!("takes less: its {key} is {after}"));
                }
            }
        }

        let lists = |parts: &[Part]| parts.iter().find_map(|(_, one)| one.get("items").cloned());
        if let (Some(old), Some(new)) = (lists(&old_parts), lists(&new_parts)) {
            self.schema(at, way, &old, &new);
        }
        self.objects(at, way, &old_parts, &new_parts);
    }

    /// What an input is when a program leaves it out, as it could before. Without a `default` that is `null`.
    fn left_out(&mut self, name: &str, old: &Value, new: &Value) {
        if old["default"] != new["default"] {
            self.lost(name, format!("was {} when it is left out, and is {}", old["default"], new["default"]));
        }
    }

    /// Of all objects that can be at a place each old one still has to be there: an event by its type, and another one by its name or its
    /// turn.
    fn objects(&mut self, at: &str, way: Way, old: &[Part], new: &[Part]) {
        fn objects<'a>(parts: &[Part<'a>]) -> (Vec<Part<'a>>, Vec<Part<'a>>) {
            let all = parts.iter().filter(|(_, one)| one["properties"].is_object());
            all.partition(|(_, one)| event_type(one).is_some())
        }
        let ((old_events, old_rest), (new_events, new_rest)) = (objects(old), objects(new));
        for (_, old) in old_events {
            let kind = event_type(old).unwrap_or_default();
            match new_events.iter().find(|(_, one)| event_type(one) == Some(kind)) {
                Some((_, new)) => self.object(kind, Way::Stored, (Some(kind), old), (Some(kind), new)),
                None => self.lost(kind, "is no type of event any more"),
            }
        }
        for (i, old) in old_rest.iter().enumerate() {
            let same = new_rest.iter().find(|(name, _)| name.is_some() && *name == old.0);
            match same.or(new_rest.get(i)) {
                Some(new) => self.object(at, way, *old, *new),
                None => self.lost(at, format!("can be no {} any more", old.0.unwrap_or("object"))),
            }
        }
    }

    fn object(&mut self, at: &str, way: Way, (old_name, old): Part, (new_name, new): Part) {
        // What a program sends is called after the operation, and what it gets after the type.
        let at = if way == Way::Sent { at } else { old_name.unwrap_or(at) };
        if let (Some(old), Some(new)) = (old_name, new_name)
            && way != Way::Sent
            && !self.seen.insert((old.into(), new.into(), way))
        {
            return;
        }
        let (needed, needed_now) = (required(old), required(new));
        for (field, schema) in old["properties"].as_object().into_iter().flatten() {
            let name = format!("{at}.{field}");
            match new["properties"].get(field) {
                None => self.lost(name, "is gone"),
                Some(_) if way != Way::Sent && needed.contains(&**field) && !needed_now.contains(&**field) => {
                    self.lost(name, "can be left out now");
                }
                Some(now) => {
                    if way == Way::Sent && !needed.contains(&**field) {
                        self.left_out(&name, schema, now);
                    }
                    self.schema(&name, way, schema, now);
                }
            }
        }
        for field in needed_now.difference(&needed) {
            match way {
                Way::Sent => self.lost(format!("{at}.{field}"), "is needed now"),
                Way::Stored => self.lost(format!("{at}.{field}"), "is `required`, and an older event does not have it"),
                Way::Got => {}
            }
        }
    }

    /// What stands beside the body: in the path, behind `?` or in a header.
    fn parameters(&mut self, at: &str, way: Way, old: &Value, new: &Value) {
        let all = |one: &Value| one["parameters"].as_array().cloned().unwrap_or_default();
        let (old, new) = (all(old), all(new));
        let is_same = |a: &Value, b: &Value| a["name"] == b["name"] && a["in"] == b["in"];
        let name = |one: &Value| format!("{at}.{}", one["name"].as_str().unwrap_or_default());
        for one in &old {
            match new.iter().find(|now| is_same(one, now)) {
                None => self.lost(name(one), "is gone"),
                Some(now) => {
                    if way == Way::Sent && one["required"] != true {
                        self.left_out(&name(one), &one["schema"], &now["schema"]);
                    }
                    self.schema(&name(one), way, &one["schema"], &now["schema"]);
                }
            }
        }
        for now in new.iter().filter(|now| way == Way::Sent && now["required"] == true) {
            if !old.iter().any(|one| is_same(one, now) && one["required"] == true) {
                self.lost(name(now), "is needed now");
            }
        }
    }

    /// The schemas of a body, for each kind that it can have.
    fn bodies(&mut self, at: &str, way: Way, old: &Value, new: &Value) {
        for (kind, body) in old["content"].as_object().into_iter().flatten() {
            match new["content"].get(kind) {
                None => self.lost(at, format!("has no {kind} any more")),
                Some(now) if body.get("schema").is_some() => self.schema(at, way, &body["schema"], &now["schema"]),
                Some(_) => {}
            }
        }
    }

    fn call(&mut self, name: &str, old: &Value, new: &Value) {
        for word in ["who", "right"] {
            let (before, after) = (&old["x-moot"][word], &new["x-moot"][word]);
            if rank(after) > rank(before) {
                self.lost(name, format!("asks for more: {word} was {before} and is {after}"));
            }
        }
        let (before, after) = (&old["x-moot"]["asks"], &new["x-moot"]["asks"]);
        if !after.is_null() && before != after {
            self.lost(name, format!("asks {after} first"));
        }
        // Whoever got no answer goes by it: it says whether to call once more.
        let (before, after) = (&old["x-moot"]["again"], &new["x-moot"]["again"]);
        if !before.is_null() && before != after && !(before == "refused" && after == "same") {
            self.lost(name, format!("does something else the second time: again was {before} and is {after}"));
        }
        let ways = ways_in(self.new, new);
        for way in ways_in(self.old, old) {
            if !ways.iter().any(|now| now.is_subset(&way)) {
                self.lost(name, format!("does not open with {way:?} any more"));
            }
        }
        self.parameters(name, Way::Sent, old, new);
        self.bodies(name, Way::Sent, &old["requestBody"], &new["requestBody"]);
        for (status, answer) in old["responses"].as_object().into_iter().flatten() {
            match new["responses"].get(status) {
                // One kind of error less, and the rest is what it was.
                None if status.starts_with(['4', '5']) && new["responses"]["default"].is_object() => {}
                None => self.lost(name, format!("never answers {status} any more")),
                Some(now) => {
                    self.bodies(name, Way::Got, answer_of(self.old, answer), answer_of(self.new, now));
                }
            }
        }
        let codes = |one: &Value| one["x-close-codes"].as_array().cloned().unwrap_or_default();
        for one in codes(old) {
            if !codes(new).iter().any(|now| now["code"] == one["code"] && now["reason"] == one["reason"]) {
                self.lost(format!("{name}.{}", one["code"]), format!("does not close with {} any more", one["reason"]));
            }
        }
    }
}

/// An answer, also when it stands under its name in `components`.
fn answer_of<'a>(document: &'a Value, answer: &'a Value) -> &'a Value {
    let name = answer["$ref"].as_str().and_then(|to| to.strip_prefix("#/components/responses/"));
    name.map_or(answer, |name| &document["components"]["responses"][name])
}

/// All that `new` takes away from whoever goes by `old`, and all that it asks more.
pub fn losses(old: &Value, new: &Value) -> BTreeSet<Loss> {
    let mut both = Compare { old, new, seen: BTreeSet::new(), found: BTreeSet::new() };
    for (path, item) in old["paths"].as_object().into_iter().flatten() {
        for (method, one) in item.as_object().into_iter().flatten().filter(|(_, one)| one.is_object()) {
            let now = &new["paths"][path][method];
            let id = one["operationId"].as_str().map(String::from);
            let name = id.unwrap_or_else(|| format!("{} {path}", method.to_uppercase()));
            let was_step = one.get("x-step-of").is_some();
            if now.is_null() || now.get("x-step-of").is_some() != was_step {
                both.found.insert(Loss { name, what: "is gone".into(), is_step: was_step });
            } else if !was_step {
                both.call(&name, one, now);
            }
        }
    }
    for (name, item) in old["webhooks"].as_object().into_iter().flatten() {
        let (one, now) = (&item["post"], &new["webhooks"][name]["post"]);
        let name = format!("webhooks.{name}");
        if now.is_null() {
            both.lost(name, "is gone");
            continue;
        }
        both.parameters(&name, Way::Got, one, now);
        both.bodies(&name, Way::Stored, &one["requestBody"], &now["requestBody"]);
    }
    // One that is gone is no value of `ApiError.code` any more.
    let codes = |document: &Value| document["x-errors"].as_array().cloned().unwrap_or_default();
    for one in codes(old) {
        let what = |one: &Value| json!([one["status"], one["exit"]]);
        if let Some(now) = codes(new).iter().find(|now| now["code"] == one["code"] && what(now) != what(&one)) {
            let name = format!("ApiError.code.{}", one["code"].as_str().unwrap_or_default());
            both.lost(name, format!("had the status and the exit {} and has {}", what(&one), what(now)));
        }
    }
    both.found
}
