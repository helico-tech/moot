//! The OpenAPI document, made from the table.

use schemars::SchemaGenerator;
use schemars::generate::{Contract, SchemaSettings};
use serde_json::{Map, Value, json};

use crate::{ErrorBody, Event, OPS, Scope, Who};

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

/// The document, and the names of types whose input and output shapes differ.
fn build() -> (Value, Vec<String>) {
    // An input may leave out a field with a default; an output always has it. So: one generator each.
    let (mut input, mut output) = (generator(Contract::Deserialize), generator(Contract::Serialize));
    let error = output.subschema_for::<ErrorBody>();
    // Not named by any path, but the web app needs its type.
    output.subschema_for::<Event>();
    let mut paths = Map::new();
    for op in OPS {
        let mut post = json!({
            "operationId": op.id,
            "summary": op.summary(),
            "tags": [op.id.split('.').next()],
            "requestBody": {"required": true, "content": {"application/json": {"schema": (op.input)(&mut input)}}},
            "responses": {
                "200": {"description": "Done", "content": {"application/json": {"schema": (op.output)(&mut output)}}},
                "default": {"description": "Not done", "content": {"application/json": {"schema": error}}},
            },
        });
        if op.who == Who::Anyone {
            post["security"] = json!([]);
        }
        let (path, item) = match op.scope {
            Scope::Server => {
                if op.who != Who::Anyone {
                    post["security"] = json!([{"session": []}]);
                }
                (format!("/api/v1/{}", op.id), json!({"post": post}))
            }
            Scope::Workspace => {
                let address =
                    json!([{"name": "workspace", "in": "path", "required": true, "schema": {"type": "string"}}]);
                (format!("/{{workspace}}/api/v1/{}", op.id), json!({"parameters": address, "post": post}))
            }
        };
        paths.insert(path, item);
    }
    let mut schemas = input.take_definitions(true);
    let mut clash = Vec::new();
    for (name, schema) in output.take_definitions(true) {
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
                "token": {"type": "http", "scheme": "bearer"},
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
