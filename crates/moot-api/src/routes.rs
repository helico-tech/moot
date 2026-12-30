//! The ways into the server that are no operation: bytes, the stream, and what other programs speak. `docs/architecture.md` says why each
//! is none. A test compares them with the router.

use schemars::SchemaGenerator;
use serde_json::{Value, json};

use crate::{ErrorBody, File, Limit, Right, Who, event};

pub struct Route {
    /// `get` or `post`.
    pub method: &'static str,
    /// As in the router: `/{workspace}/files/{id}/{name}`.
    pub path: &'static str,
    /// What it does, without a full stop.
    pub summary: &'static str,
    /// What else one has to know, in whole sentences.
    pub details: &'static str,
    pub who: Who,
    /// What a token needs for it. `None`: it takes no token.
    pub right: Option<Right>,
    pub limit: Option<Limit>,
    /// Whether an address with a `key` in it opens it too: `file.upload` and `file.download` make those.
    pub(crate) takes_a_key: bool,
    /// The rest of it in the document: what it takes, and what it answers.
    pub(crate) shape: fn(&mut SchemaGenerator) -> Value,
}

/// Why the server ends a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Close {
    pub code: u16,
    pub reason: &'static str,
    /// What the client does then.
    pub then: &'static str,
}

const fn close(code: u16, reason: &'static str, then: &'static str) -> Close {
    Close { code, reason, then }
}

/// contract.md, section 5, "The stream".
impl Close {
    pub const RESET: Self =
        close(1000, "reset", "Something is missing: call `client.boot`, and connect with the `seq` that it gives.");
    pub const RESTARTING: Self = close(1001, "restarting", "Connect again, first after 1 second.");
    pub const NEW_COOKIE: Self = close(1001, "new cookie", "For a browser. Connect again.");
    pub const BAD_SINCE: Self =
        close(4400, "bad since", "`since` is no number: call `client.boot`, and connect with the `seq` that it gives.");
    pub const SIGNED_OUT: Self =
        close(4401, "signed out", "Stop. Your token or session does not work here, or has ended.");
    pub const DEACTIVATED: Self =
        close(4401, "deactivated", "Stop. There is no workspace here, or you are not in it any more.");
    pub const TOO_SLOW: Self = close(
        4408,
        "too slow",
        "You were more than 1,024 events behind. Connect again with the last `seq` that you have.",
    );
    pub const TOO_MANY: Self = close(4429, "too many streams", "You have 20 open. Wait 30 seconds, and connect again.");

    pub const ALL: [Self; 8] = [
        Self::RESET,
        Self::RESTARTING,
        Self::NEW_COOKIE,
        Self::BAD_SINCE,
        Self::SIGNED_OUT,
        Self::DEACTIVATED,
        Self::TOO_SLOW,
        Self::TOO_MANY,
    ];
}

fn parameter(place: &str, name: &str, kind: &str, text: &str) -> Value {
    json!({"name": name, "in": place, "required": place == "path", "description": text, "schema": {"type": kind}})
}

fn answer(text: &str, kind: &str, schema: Value) -> Value {
    json!({"description": text, "content": {kind: {"schema": schema}}})
}

/// Whatever is not described on its own.
fn not_done(generator: &mut SchemaGenerator) -> Value {
    answer("Not done", "application/json", generator.subschema_for::<ErrorBody>().into())
}

/// Bytes of any type.
const ANY: &str = "*/*";

/// Every one that a program can use, in the order of the document. The two of the login provider are not here: it sends browsers there.
pub static ROUTES: &[Route] = &[
    Route {
        method: "get",
        path: "/{workspace}/api/v1/events",
        summary: "Follow what happens, as a WebSocket",
        details: "Call `client.boot` first, and send its `seq` as `since`: then nothing falls in between. Each frame is one text with \
            one event in it. What you send is not read. First come the stored events after `since`, then a `presence` and a `ping`, and \
            from there on what happens. A `ping` comes every 15 seconds. Keep the highest `seq` that you have seen, also that of a \
            `ping`. When the connection breaks, or nothing comes for 35 seconds, connect again with it: after 1 second, then 2, 4, 8, \
            16, and from there on every 30. Start over at 1 once a connection held for 30 seconds. A stream that cannot be opened is \
            opened all the same, and closed with a code that says why: they are in `x-close-codes`. After any other code connect again.",
        who: Who::Member,
        right: Some(Right::Read),
        limit: None,
        takes_a_key: false,
        shape: |g| {
            let codes = Close::ALL.map(|one| json!({"code": one.code, "reason": one.reason, "then": one.then}));
            json!({
                "parameters": [
                    parameter("query", "since", "integer", "The last `seq` that you have. Without it nothing from before comes."),
                ],
                "responses": {
                    "101": answer("The stream is open. This is one frame of it", "application/json", event::any(g).into()),
                    "default": not_done(g),
                },
                "x-close-codes": codes,
            })
        },
    },
    Route {
        method: "post",
        path: "/{workspace}/api/v1/files",
        summary: "Upload a file, to send it with a message",
        details: "The body is the bytes of the file and not a form: curl --data-binary @plan.pdf. The answer is the file, and \
            `message.send` takes its id in `file_ids`. `Content-Type` says what it is, unless the first bytes say something else. \
            The most bytes in one file are `max_upload` of `client.boot`. At most 10 at the same time. \
            You can have up to 1 GB of unsent files per workspace. Each copy counts. Avatars do not count. \
            To make room, send or delete unsent files or wait for them to expire after 24 hours. \
            For whoever has an address of `file.upload`: post the bytes there as it stands, once, without a token. Then the name, the \
            type and the size of the picture are those that it was asked with.",
        who: Who::Member,
        right: Some(Right::Write),
        limit: Some(Limit::Uploads),
        takes_a_key: true,
        shape: |g| {
            json!({
                "parameters": [
                    parameter("query", "name", "string", "What to call the file, with its ending. It is needed, but at an address of `file.upload`."),
                    parameter("query", "width", "integer", "Of a picture, in pixels, so that it gets its place before it is there."),
                    parameter("query", "height", "integer", "Of a picture, in pixels. Send both, or none."),
                ],
                "requestBody": {"required": true, "description": "The bytes of the file, of any type.", "content": {ANY: {}}},
                "responses": {
                    "200": answer("The file is there", "application/json", g.subschema_for::<File>().into()),
                    "default": not_done(g),
                },
            })
        },
    },
    Route {
        method: "get",
        path: "/{workspace}/files/{id}/{name}",
        summary: "Get the bytes of a file",
        details: "This is `File.url`: join it to the address of the server. Whoever can read the message can get it. At most 20 at the same \
            time: the next one waits its turn. A browser that opens an address without the right to it gets the web app and no JSON. An \
            address of `file.download` needs no token.",
        who: Who::Member,
        right: Some(Right::Read),
        limit: None,
        takes_a_key: true,
        shape: |g| {
            let range = json!({"description": "Which bytes these are, and of how many.", "schema": {"type": "string"}});
            let tag =
                json!({"description": "Of the bytes. It never changes for one file.", "schema": {"type": "string"}});
            json!({
                "parameters": [
                    parameter("path", "id", "integer", "The file: its id."),
                    parameter("path", "name", "string", "For people. Any name gives the file."),
                    parameter("header", "Range", "string", "One part of it: `bytes=0-499`, `bytes=500-` or `bytes=-500`. More than one part, or another unit, gives all of it."),
                    parameter("header", "If-Range", "string", "The `ETag` that you have. `Range` counts only when it is still that one."),
                    parameter("header", "If-None-Match", "string", "The `ETag` that you have. When it is still that one, the answer is 304."),
                ],
                "responses": {
                    "200": {"description": "All of it", "headers": {"ETag": tag}, "content": {ANY: {}}},
                    "206": {
                        "description": "The part that `Range` asked for",
                        "headers": {"ETag": tag, "Content-Range": range},
                        "content": {ANY: {}},
                    },
                    "304": {"description": "You have it already"},
                    "416": answer("It has no such part", "application/json", g.subschema_for::<ErrorBody>().into()),
                    "default": not_done(g),
                },
            })
        },
    },
    Route {
        method: "post",
        path: "/{workspace}/hooks/{token}",
        summary: "Post into the channel of an incoming webhook",
        details: "This is `post_url` of `webhook.create`. Whoever has the address can post, and nobody signs in. It takes what is made for \
            Slack too: other fields are passed over, and links and escapes of Slack become Markdown.",
        who: Who::Anyone,
        right: None,
        limit: Some(Limit::Hook),
        takes_a_key: false,
        shape: |g| {
            let body = json!({
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": {"type": "string", "description": "What it says, in Markdown. After 8,000 characters it is cut."},
                    "nonce": {
                        "type": "string",
                        "description": "A text of your own, up to 64 characters, new for each message. A second try with the same one \
                            sends nothing new.",
                    },
                },
            });
            json!({
                "parameters": [parameter("path", "token", "string", "The secret in the address.")],
                "requestBody": {"required": true, "content": {"application/json": {"schema": body}}},
                "responses": {
                    "200": answer("It is in the channel", "text/plain", json!({"type": "string", "description": "`ok`"})),
                    "default": not_done(g),
                },
            })
        },
    },
    mcp("/{workspace}/mcp", "Use the operations of a workspace over MCP"),
    mcp("/mcp", "Use the operations of the server over MCP"),
    Route {
        method: "get",
        path: "/api/v1/openapi.json",
        summary: "Get this document, for the version of this server",
        details: "",
        who: Who::Anyone,
        right: None,
        limit: None,
        takes_a_key: false,
        shape: |_| json!({"responses": {"200": answer("The document", "application/json", json!({"type": "object"}))}}),
    },
    Route {
        method: "get",
        path: "/healthz",
        summary: "See whether the server answers",
        details: "",
        who: Who::Anyone,
        right: None,
        limit: None,
        takes_a_key: false,
        shape: |_| {
            let ok = json!({"type": "string", "description": "`ok`"});
            json!({"responses": {"200": answer("It does", "text/plain", ok)}})
        },
    },
    Route {
        method: "get",
        path: "/healthz/full",
        summary: "See whether the server can write to disk",
        details: "For monitoring, not for deciding when to restart. The binary checks once a minute. The Cloudflare Worker checks on demand and keeps the result for up to a minute.",
        who: Who::Anyone,
        right: None,
        limit: None,
        takes_a_key: false,
        shape: |_| {
            json!({"responses": {
                "200": answer("It can", "text/plain", json!({"type": "string", "description": "`ok`"})),
                "503": answer("The disk is full or a database cannot be written", "text/plain", json!({"type": "string", "description": "`not well`"})),
            }})
        },
    },
];

const fn mcp(path: &'static str, summary: &'static str) -> Route {
    Route {
        method: "post",
        path,
        summary,
        details: "Streamable HTTP, without sessions. Take a client for MCP: this address and a token are all that it needs. Each operation is a \
            tool, whose name is `tool` in `x-moot`.",
        who: Who::Anyone,
        // Each tool says what it needs.
        right: None,
        limit: None,
        takes_a_key: false,
        shape: |g| {
            let message = json!({"type": "object"});
            json!({
                "security": [{"token": []}, {}],
                "requestBody": {"required": true, "content": {"application/json": {"schema": message}}},
                "responses": {
                    "200": answer("The answer, in JSON-RPC", "application/json", message),
                    "default": not_done(g),
                },
            })
        },
    }
}
