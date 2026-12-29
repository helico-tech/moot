# Rust stack

How to use moot's Rust libraries. Every Rust, SQL and TypeScript block below is cut from a program that was
compiled and run on 24 December 2026 with Rust 1.100.1 on macOS 27.3 (Apple M5 Pro). What did not run is
under [not checked](#not-checked). `// …` marks a cut. The rules come from the
[contract](../design/contract.md); this page says how to write them. The program is smaller than moot: where its types,
names or texts differ from the contract, the contract wins.

The program had 8 operations, 32 tests, and passed `cargo clippy --workspace --all-targets -- -D warnings`.

## Versions

The root `Cargo.toml`. Each number is the newest release that worked, and the one in the lock file.

```toml
[workspace]
resolver = "3"
members = ["crates/*"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.100"

[workspace.dependencies]
moot-api = { path = "crates/moot-api" }
moot-server = { path = "crates/moot-server" }
moot-web = { path = "crates/moot-web" }
axum = { version = "0.8.9", features = ["ws"] }
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["string"] }
futures-util = "0.3.34"                # tests, background tasks and `moot watch`
getrandom = "0.4.4"
http = "1.6.0"                         # names the type rmcp puts the request in
hyper = { version = "1.13.1", features = ["http1", "server"] }   # what axum::serve uses, with a time limit (ADR 0002)
hyper-util = { version = "0.1.22", features = ["service", "tokio"] }
reqwest = { version = "0.13.5", default-features = false, features = ["json", "rustls"] }
rmcp = { version = "3.17.0", default-features = false, features = ["server", "transport-streamable-http-server"] }
rusqlite = { version = "0.44.0", features = ["bundled"] }
rustix = { version = "1.1.7", features = ["fs", "param", "process"] } # log files, free disk, clock ticks and the limit of open files (ADR 0009)
schemars = { version = "1.2.3", features = ["preserve_order"] }
serde = { version = "1.0.230", features = ["derive"] }
serde_json = "1.0.157"
sha2 = "0.11.3"
strsim = "0.11.1"                      # "Did you mean", for a setting (ADR 0010)
tokio = { version = "1.55.0", features = ["macros", "net", "rt-multi-thread", "signal", "sync", "time"] }
tokio-tungstenite = { version = "0.29.0", features = ["rustls-tls-native-roots"] }   # not 0.30: the one axum 0.8.9 uses
toml = { version = "1.2.3", default-features = false, features = ["parse", "std"] }   # config.toml (ADR 0010)
tower = "0.5.3"                        # tests: `ServiceExt::oneshot`
tracing = { version = "0.1.45", default-features = false, features = ["release_max_level_warn", "std"] }   # what libraries warn of (ADR 0009)
web-push-native = "0.6.0"
openidconnect = { version = "4.1.0", default-features = false }   # a login provider (ADR 0006)
webauthn-rs = { version = "0.6.3", default-features = false, features = ["conditional-ui"] }   # passkeys (ADR 0004)
webauthn-rs-proto = "0.6.3"            # for ResidentKeyRequirement, which webauthn-rs does not pass on

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"

[profile.release]
lto = "fat"
codegen-units = 1
strip = "symbols"
```

| Crate | Uses |
|---|---|
| `moot-api` | schemars, serde, serde_json |
| `moot-server` | moot-api, axum, base64, futures-util, getrandom, hmac, http, openidconnect, reqwest, rmcp, rusqlite, rustix, serde, serde_json, sha2, strsim, tokio, toml, tracing, web-push-native, webauthn-rs, webauthn-rs-proto |
| `moot-server`, tests | tempfile, tokio-tungstenite, tower, and rmcp with the features `client` and `transport-streamable-http-client-reqwest` |
| `moot-web` | axum |
| `moot` | moot-api, moot-server, moot-web, axum, clap, futures-util, reqwest, rpassword, rustix, serde_json, tokio, tokio-tungstenite |
| `moot`, tests | base64, getrandom, sha2, tempfile, web-push-native: a passkey in software |

Not in the program, but in the list: `hmac = "0.13.0"` (signs outgoing webhooks), `rpassword = "7.5.5"` (asks for the
token in `moot login`, and does not show it) and `tempfile = "3.27.0"` (tests). They are the newest releases; no code here used them. ADR 0001
accepts this list; another crate needs an ADR of its own.

- Each crate has `[lints] workspace = true` and takes every dependency with `workspace = true`.
- `clippy.toml`: `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true`, `allow-panic-in-tests = true`, and what would go around the log ([below](#the-log)).
- `rustfmt.toml`: `max_width = 120`, `use_small_heuristics = "Max"`.
- rusqlite's `bundled` brings SQLite 3.55.0, with FTS5 on.
- `web-push-native`, not `web-push`: `web-push` 0.11.0 links OpenSSL (from Homebrew on a Mac), so the binary
  no longer stands alone, and it builds a request for `http` 0.2.

## The operation table

`moot-api` has the rows inside a macro that takes the name of another macro. `moot-api` turns the rows into
data, `moot-server` turns the same rows into handlers.

```rust
// moot-api/src/ops.rs
/// The table. Give it the name of a macro; that macro gets every row, those of the server and those of a workspace apart.
///
/// A row: what it does, what else one has to know, an example or more with `$` before it, `noun.verb(what the CLI takes without a
/// flag, in order)`, the kind, who, what a token needs for it, what a second call does, the input and the output.
#[macro_export]
macro_rules! operations {
    ($with:ident) => {
        $with! {
            server {
                /// Show the version of a server, and whether it is set up
                /// $ moot server info --server https://chat.example.com
                server.info(): Query, Anyone, read, same, Nothing => ServerInfo;
                // …
            }
            workspace {
                /// Delete a message for everyone
                /// Only who wrote it and admins can. Its files go too, and nobody can bring it back.
                /// $ moot message delete 4210
                message.delete(message_id): Destructive, Member, write, refused, OneMessage => Done;
                // …
            }
        }
    };
}
```

A macro that takes the rows matches them like this. A row without a word, or with one that `right!` does not know, does not compile.
`steps!` has the calls that are HTTP only, in the same way.

```rust
macro_rules! table {
    ($($scope:ident {$(
        $(#[doc = $text:literal])+
        $noun:ident . $verb:ident ($($positional:ident),*):
            $kind:ident, $who:ident, $right:ident, $again:ident, $in:ty => $out:ty;
    )*})*) => {
        pub static OPS: &[Op] = &[$($(Op {
            id: concat!(stringify!($noun), ".", stringify!($verb)),
            tool: concat!(stringify!($noun), "_", stringify!($verb)),
            texts: &[$($text),+],
            scope: scope!($scope),
            positional: &[$(stringify!($positional)),*],
            kind: Kind::$kind,
            who: Who::$who,
            right: right!($right),
            again: again!($again),
            input: |g| g.subschema_for::<$in>(),
            output: |g| g.subschema_for::<$out>(),
        }),*),*];
    };
}
operations!(table);

/// The input as one JSON Schema object without references: what MCP and the CLI read.
fn schema_of(input: fn(&mut SchemaGenerator) -> Schema) -> Map<String, Value> {
    let settings = SchemaSettings::draft2020_12().with(|s| {
        s.inline_subschemas = true;
        s.meta_schema = None;
    });
    let mut schema = input(&mut settings.into_generator());
    std::mem::take(schema.ensure_object())
}
```

```rust
// moot-server/src/ops/mod.rs: one private module per noun
type Answer<'a> = Pin<Box<dyn Future<Output = Result<Value, ApiError>> + Send + 'a>>;
type Handler = for<'a> fn(&'a App, &'a Cx, Value) -> Answer<'a>;

macro_rules! handlers {
    ($($scope:ident {$(
        $(#[doc = $text:literal])+
        $noun:ident . $verb:ident ($($positional:ident),*):
            $kind:ident, $who:ident, $right:ident, $again:ident, $in:ty => $out:ty;
    )*})*) => {
        /// In the order of `moot_api::OPS`: both come from the one table. In the code those of the server take the server, not the app.
        pub static HANDLERS: &[Handler] = &[$($(|app, cx, input| Box::pin(async move {
            let input: $in = serde_json::from_value(input).map_err(|e| ApiError::new(ErrorCode::Invalid, e.to_string()))?;
            let output: $out = $noun::$verb(app, cx, input).await?;
            serde_json::to_value(output).map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
        })),*),*];
    };
}
moot_api::operations!(handlers);
```

```rust
// moot-server/src/ops/message.rs
pub async fn send(app: &App, cx: &Cx, input: SendMessage) -> Result<Message, ApiError> {
    let me = cx.user()?.id;
    if input.text.trim().is_empty() && input.files.is_empty() {
        return Err(ApiError::new(ErrorCode::Invalid, "Write something, or add a file."));
    }
    let message = app
        .store
        .write(move |tx, out| {
            let channel = store::channel_id(tx, &input.channel)?;
            let message = store::add_message(tx, channel, me, &input.text, input.thread)?;
            let body = EventBody::MessageCreated { message: message.clone(), thread: None };
            out.events.push(Sent::to_channel(channel, body));
            Ok(message)
        })
        .await?;
    Ok(message)
}
```

```rust
// moot-server/src/lib.rs: HTTP and MCP both go through these two
fn admit(cx: &Cx, id: &str) -> Result<usize, ApiError> {
    let i = OPS
        .iter()
        .position(|op| op.id == id)
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("There is no operation called {id}.")))?;
    if OPS[i].who != Who::Anyone {
        let user = cx.user()?;
        if OPS[i].who == Who::Admin && user.role == Role::Member {
            return Err(ApiError::new(ErrorCode::Forbidden, "Only an admin can do this."));
        }
    }
    Ok(i)
}

async fn run(app: &App, cx: &Cx, i: usize, mut input: Value) -> Result<Value, ApiError> {
    // `null` and a field left out are the same, also for a field with a default.
    if let Value::Object(fields) = &mut input {
        fields.retain(|_, v| !v.is_null());
    }
    ops::HANDLERS[i](app, cx, input).await
}
```

| Mistake | What stops it |
|---|---|
| A row without a handler | compile error E0425, ``cannot find function `delete` in module `message` `` |
| A handler with the wrong input or output type | compile error E0308 |
| A handler without a row | clippy, ``function `pin` is never used``. Only while `mod ops;` and the modules in it are private |
| An id used twice, a positional that is not a field, an input that allows unknown fields | the test `rows_are_sound` in `moot-api` |

- A handler is an `async fn` and opens the transaction itself, so `auth.finish` can check the passkey before
  it takes the writer.
- `Cx` has the user, the cookie's name for this request and a `OnceLock<String>` for a `Set-Cookie` value. The route
  copies it to the answer.
- `///` text reaches a macro with the space after the slashes: `trim()` it.

## Types

| Case | Write |
|---|---|
| Input | `#[derive(Deserialize, JsonSchema)] #[serde(deny_unknown_fields)]` |
| Output | `#[derive(Serialize, JsonSchema)]`. An `Option` field is always there, as `null` |
| List | `#[schemars(rename = "{T}List")] pub struct List<T>` gives `UserList`; the default is `List_for_User`. Use `//` above it: a `///` text is copied as it is, `{T}` and all |
| Id or name | the enum below. Without `expecting` a person reads `data did not match any variant of untagged enum ChannelRef` |

```rust
/// A channel's id, or its name.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "expected a channel's id or its name")]
pub enum ChannelRef {
    Id(i64),
    Name(String),
}

/// One frame of `GET /api/v1/events`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    /// The place to resume from. Not on `typing`, `presence` and `reset`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    pub at: i64,
    #[serde(flatten)]
    pub body: EventBody,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", content = "data")]
pub enum EventBody {
    #[serde(rename = "message.created")]
    MessageCreated { message: Message, thread: Option<ThreadState> },
    #[serde(rename = "message.deleted")]
    MessageDeleted { id: i64, channel_id: i64 },
    #[serde(rename = "typing")]
    Typing { channel_id: i64, user_id: i64 },
    #[serde(rename = "ping")]
    Ping { version: String },
    /// Call `client.boot` again.
    #[serde(rename = "reset")]
    Reset {},
}
```

## The HTTP route

```rust
// moot-server/src/http.rs
/// `ApiError` lives in another crate, so `IntoResponse` needs a type of our own.
pub struct Fail(ApiError);

fn json_body(headers: &HeaderMap, body: Result<Bytes, BytesRejection>) -> Result<Value, ApiError> {
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::new(ErrorCode::TooLarge, "That is too much text for one request."),
        _ => invalid(e.body_text()),
    })?;
    // No form can send this type, so a form on another site cannot get past here.
    if !headers.get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"application/json")) {
        return Err(invalid("Send JSON, with content-type: application/json."));
    }
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(&body).map_err(|e| invalid(format!("That is not JSON: {e}.")))
}

async fn operation(
    State(app): State<App>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fail> {
    let cx = Cx::new(auth::identify(&app, &headers).await?, auth::cookie_name(&app, &headers));
    let op = admit(&cx, &id)?;
    let output = run(&app, &cx, op, json_body(&headers, body)?).await?;
    let mut res = ([(header::CACHE_CONTROL, "no-store")], Json(output)).into_response();
    if let Some(cookie) = cx.cookie.get().and_then(|c| HeaderValue::from_str(c).ok()) {
        res.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(res)
}

/// Without the web app: the binary adds it with `.fallback(moot_web::asset)`.
pub fn router(app: App) -> Router {
    let nothing = async || Fail(ApiError::new(ErrorCode::NotFound, "There is nothing here."));
    let mut r = Router::new().route("/api/v1/{op}", post(operation).layer(DefaultBodyLimit::max(256 * 1024)));
    for (path, route) in fixed(&app) {
        r = r.route(path, route);
    }
    r.route("/api/{*rest}", any(nothing)).method_not_allowed_fallback(nothing).with_state(app)
}
```

```rust
// moot-server/src/auth.rs
/// A browser says where a request comes from. Host and port only: TLS may end at a proxy in front.
fn same_origin(headers: &HeaderMap) -> bool {
    let origin = headers.contains_key(header::ORIGIN).then(|| {
        text(headers, header::ORIGIN)
            .and_then(|o| o.split_once("://"))
            .zip(text(headers, header::HOST))
            .is_some_and(|((_, from), to)| from.eq_ignore_ascii_case(to))
    });
    let site = headers.contains_key("sec-fetch-site").then(|| text(headers, "sec-fetch-site") == Some("same-origin"));
    match (origin, site) {
        (None, None) => false,
        (origin, site) => origin.unwrap_or(true) && site.unwrap_or(true),
    }
}
```

```rust
// moot-server/src/auth.rs; `App.url` is `MOOT_URL`
/// The one name that fits this request: a page on plain HTTP can set `moot_session`, but not `__Host-` names.
/// From 0.5.0 the plain one has the port of `Host` behind it: contract.md, section 6, "Lifetimes and secrets".
pub fn cookie_name(app: &App, headers: &HeaderMap) -> &'static str {
    let ours = app.url.as_deref().and_then(|u| u.strip_prefix("https://"));
    let https = text(headers, "x-forwarded-proto") == Some("https")
        || ours.zip(text(headers, header::HOST)).is_some_and(|(a, b)| a.trim_end_matches('/').eq_ignore_ascii_case(b));
    if https { "__Host-moot_session" } else { "moot_session" }
}
```

Tested: 200, 400 (seven kinds), 401, 403, 404, 413, all with a JSON body; cookie with the right `Origin`, a wrong
one and none; a bearer token with a wrong `Origin` (allowed); a session secret sent as a bearer token (401); with an https `MOOT_URL`
the cookie is `__Host-moot_session` with `Secure`, and the same secret under the plain name is a 401.

- `Fail` exists because `ApiError` is in another crate: Rust does not allow `impl IntoResponse for ApiError` in
  `moot-server`. Its `IntoResponse` gives `code.status()`, `Json(ErrorBody { error })` and `no-store`.
- `fixed(&app)` is a `Vec<(&'static str, MethodRouter<App>)>` with the routes outside the table.
- `auth::identify(&app, &headers) -> Result<Option<User>, ApiError>`: the bearer token if there is one, else the
  cookie, which counts only when `same_origin`. `GET /files/…` must not ask for `same_origin`: a browser on plain HTTP
  sends neither header for an image. Give that route its own way in (the program had no files).
- Take the body as `Result<Bytes, BytesRejection>`, else axum answers 413 with plain text. That is not enough for a body far
  over the limit: with 2 MB the client was still sending when the connection closed, and saw a broken pipe instead of the
  413. moot reads such a body on, up to 10 MB, and throws it away (`read` in `http.rs`).
- serde fills a struct from a JSON list too, so `[]` passes as an input without fields. Ask for an object first.
- Test it without a socket: `router(app).oneshot(request).await`, with `tower::ServiceExt`.
- axum has no list of its routes. For the test that compares them, read the quoted paths out of
  `format!("{router:?}")`, up to `fallback_router`. The router must have no web app fallback then.
- serde's messages do not name the field (``invalid type: integer `7`, expected a string``), so `field` is
  `null` for a wrong type. A handler's own checks can set it.

## OpenAPI and the web app's types

```rust
// moot-api/src/openapi.rs
fn generator(contract: Contract) -> SchemaGenerator {
    SchemaSettings::draft2020_12()
        .with(|s| {
            s.definitions_path = "/components/schemas".into();
            s.meta_schema = None;
            s.contract = contract;
        })
        .into_generator()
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
        paths.insert(format!("/api/v1/{}", op.id), json!({"post": post}));
    }
    let mut schemas = input.take_definitions(true);
    let mut clash = Vec::new();
    for (name, schema) in output.take_definitions(true) {
        if schemas.get(&name).is_some_and(|s| *s != schema) {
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
                "session": {"type": "apiKey", "in": "cookie", "name": "moot_session"},
            },
        },
    });
    (document, clash)
}
```

The test `one_name_one_shape` checks that `build().1` is empty. A type used in both an input and an output,
with a `#[serde(default)]` field, makes it fail.

```sh
npx -y openapi-typescript@7.13.0 docs/openapi.json --default-non-nullable=false -o crates/moot-web/ui/src/api/schema.gen.ts
```

- Without `--default-non-nullable=false`, a field with a default is required in TypeScript.
- Do not add `openapi-typescript` to `package.json`: it wants TypeScript 5 and npm refuses it beside
  TypeScript 7 (`ERESOLVE`). With `--legacy-peer-deps` or `overrides` it fails too. `npx` works.

```ts
import type { components, operations } from "./schema.gen";

export type OpId = keyof operations;
export type In<K extends OpId> = operations[K]["requestBody"]["content"]["application/json"];
export type Out<K extends OpId> = operations[K]["responses"][200]["content"]["application/json"];
export type ApiError = components["schemas"]["ApiError"];
export type MootEvent = components["schemas"]["Event"];

export async function call<K extends OpId>(id: K, input: In<K>): Promise<Out<K>> {
  const res = await fetch(`/api/v1/${id}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(input),
  });
  const body = await res.json();
  if (!res.ok) throw body.error as ApiError;
  return body;
}
```

`tsc` 7.1.2 with `--strict` accepts it, refuses a missing field, an unknown field and an unknown operation, and
sees that a `switch` over `MootEvent.type` is complete. `redocly lint` calls the document valid.

## MCP

```rust
// moot-server/src/mcp.rs
#[derive(Clone)]
pub struct Mcp {
    app: App,
    tools: Arc<Vec<Tool>>,
}

pub fn service(app: App) -> StreamableHttpService<Mcp, NeverSessionManager> {
    let tools = OPS.iter().filter(|op| op.mcp).map(|op| {
        let hints = ToolAnnotations::new()
            .read_only(op.kind == Kind::Query)
            .destructive(op.kind == Kind::Destructive)
            .open_world(true); // The text in the answers comes from others.
        Tool::new(op.tool, op.summary(), op.input_schema()).with_annotations(hints)
    });
    let server = Mcp { app, tools: Arc::new(tools.collect()) };
    let config = StreamableHttpServerConfig::default()
        // Old clients get no session either: every POST stands alone, and the answer is plain JSON.
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(256 * 1024)
        // The default is localhost only, 403 for any other name. It is there against DNS rebinding,
        // which cannot work here: the page would need the token.
        .disable_allowed_hosts();
    StreamableHttpService::new(move || Ok(server.clone()), Arc::new(NeverSessionManager::default()), config)
}

impl ServerHandler for Mcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("moot", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.as_ref().clone()))
    }

    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let op = OPS
            .iter()
            .find(|op| op.mcp && op.tool == req.name)
            .ok_or_else(|| ErrorData::invalid_params(format!("There is no tool called {}.", req.name), None))?;
        // `mcp_auth` put the user on the HTTP request.
        let user = ctx.extensions.get::<http::request::Parts>().and_then(|p| p.extensions.get::<User>()).cloned();
        let cx = Cx::new(user, "");
        let input = Value::Object(req.arguments.unwrap_or_default());
        let done = match admit(&cx, op.id) {
            Ok(i) => run(&self.app, &cx, i, input).await,
            Err(e) => Err(e),
        };
        // A failed operation is a tool error and not a protocol error, so that the agent can read it.
        Ok(match done {
            Ok(output) => CallToolResult::structured(output),
            Err(error) => CallToolResult::structured_error(json!(ErrorBody { error })),
        }
        .into())
    }
}
```

The route is `any_service(mcp::service(app)).layer(middleware::from_fn_with_state(app, mcp_auth))`. `mcp_auth` looks
at `Authorization` only and never at the cookie, puts the user on the request with
`req.extensions_mut().insert(user)`, or answers 401 with `WWW-Authenticate: Bearer`.

The revision of 2026-07-28 drops the `initialize` handshake and sessions. For this code:

| | Client of 2026-07-28 | Older client |
|---|---|---|
| Start | `server/discover`, or straight to a call | `initialize`, then calls |
| Session | none | none either: `NeverSessionManager` and `with_legacy_session_mode(false)` |
| Each POST | headers `MCP-Protocol-Version`, `Mcp-Method`, and `Mcp-Name` for a call; `_meta` with the version, client and capabilities. rmcp checks them: without `Mcp-Name` it answers error -32020 | nothing extra |
| `GET /mcp` | 405 | 405: the server never speaks first |
| Handler | the same | the same |

So a restart breaks no client, and nothing is kept between two calls.

| Client | Result |
|---|---|
| rmcp 3.17 client, both ways to start | list, call, failed call, unknown tool: all right |
| `@modelcontextprotocol/sdk` 1.32.3 | the same; it uses 2025-11-25 |
| MCP inspector 2.20.0 with `--cli`; curl with 2025-06-18 and with 2026-07-28 | a call is right, without a call before it |

- A client must send `Accept: application/json, text/event-stream`, else 406.
- rmcp allows only localhost in `Host` unless told otherwise. Without `disable_allowed_hosts()`, a server at
  `chat.example.com` answers 403.
- `http::request::Parts` must be the type of `http` 1.x, hence that dependency.

## The event stream

```rust
// moot-server/src/events.rs
const PAGE: u32 = 500;

#[derive(serde::Deserialize)]
pub struct Since {
    since: Option<String>,
}

/// CORS does not cover WebSockets: the origin check in `identify` keeps other sites out.
pub async fn stream(
    State(app): State<App>,
    Query(q): Query<Since>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, Fail> {
    let user = match auth::identify(&app, &headers).await {
        Err(e) if e.code == ErrorCode::Forbidden => return Err(e.into()),
        user => user,
    };
    // A browser cannot read why an upgrade was refused, so from here on problems are close codes.
    Ok(ws.max_message_size(4096).on_upgrade(async move |mut socket| {
        let why = match (user, q.since.map(|s| s.parse::<i64>()).transpose()) {
            // The database is busy: not a reason to sign anyone out.
            (Err(_), _) => Ok((1001, "restarting")),
            (Ok(None), _) => Ok((4401, "signed out")),
            (_, Err(_)) => Ok((4400, "bad since")),
            (Ok(Some(user)), Ok(since)) => run(&app, &headers, &user, since, &mut socket).await,
        };
        if let Ok((code, reason)) = why {
            let frame = CloseFrame { code, reason: reason.into() };
            if put(&app, &mut socket, Message::Close(Some(frame))).await.is_ok() {
                // Wait for the answer, else the client sees 1006.
                let _ = timeout(app.times.write, async { while let Some(Ok(_)) = socket.recv().await {} }).await;
            }
        }
    }))
}

async fn put(app: &App, socket: &mut WebSocket, m: Message) -> Result<(), Error> {
    timeout(app.times.write, socket.send(m)).await.map_err(Error::new)?
}

/// The events that are not stored: `ping` and `reset`.
async fn send(app: &App, socket: &mut WebSocket, seq: Option<i64>, body: EventBody) -> Result<(), Error> {
    let text = serde_json::to_string(&Event { seq, at: store::now(), body }).map_err(Error::new)?;
    put(app, socket, Message::Text(text.into())).await
}

/// Too simple for moot: it must also check the channel.
fn visible(frame: &Frame, user: &User) -> bool {
    frame.user_id.is_none_or(|id| id == user.id)
}

/// A database that is busy or broken is no reason to sign anyone out.
async fn signed_in(app: &App, headers: &HeaderMap) -> bool {
    !matches!(auth::identify(app, headers).await, Ok(None))
}

/// `Ok`: close with this. `Err`: the socket is gone.
async fn run(app: &App, headers: &HeaderMap, user: &User, since: Option<i64>, socket: &mut WebSocket) -> Result<(u16, &'static str), Error> {
    // Listen first, then read: an event in between comes twice and is skipped by its seq.
    let mut live = app.store.subscribe();
    // After the line above, so a sign-out in between is not missed.
    if !signed_in(app, headers).await { return Ok((4401, "signed out")) }
    let mut last = match since {
        Some(since) => since,
        None => match app.store.read(store::newest_seq).await {
            Ok(newest) => newest,
            Err(_) => return Ok((1001, "restarting")),
        },
    };
    if since.is_some() {
        loop {
            let Ok(page) = app.store.read(move |tx| store::events_after(tx, last, PAGE)).await else {
                return Ok((1001, "restarting"));
            };
            let Some(page) = page else {
                send(app, socket, None, EventBody::Reset {}).await?;
                return Ok((1000, "reset"));
            };
            let Some(newest) = page.last().and_then(|f| f.seq) else { break };
            for frame in page.into_iter().filter(|f| visible(f, user)) {
                put(app, socket, Message::Text(frame.text.into())).await?;
            }
            last = newest;
        }
    }
    let mut ping = interval(app.times.ping); // The first tick is now: it says "you are up to date".
    let mut heard = Instant::now();
    let mut stopping = app.stopping.clone();
    loop {
        tokio::select! {
            _ = stopping.changed() => return Ok((1001, "restarting")),
            got = live.recv() => match got {
                Ok(live) => match &*live {
                    Live::Check { user_id } => {
                        if *user_id == user.id && !signed_in(app, headers).await { return Ok((4401, "signed out")) }
                    }
                    Live::Event(frame) => {
                        if let Some(seq) = frame.seq {
                            if seq <= last { continue }
                            last = seq;
                        }
                        if visible(frame, user) { put(app, socket, Message::Text(frame.text.as_str().into())).await?; }
                    }
                },
                // It comes back with its last seq and reads the rest from the database.
                Err(RecvError::Lagged(_)) => return Ok((4408, "too slow")),
                Err(RecvError::Closed) => return Ok((1001, "restarting")),
            },
            _ = ping.tick() => {
                if heard.elapsed() > app.times.silence { return Ok((1001, "restarting")) }
                if !signed_in(app, headers).await { return Ok((4401, "signed out")) }
                send(app, socket, Some(last), EventBody::Ping { version: env!("CARGO_PKG_VERSION").into() }).await?;
                put(app, socket, Message::Ping(Bytes::new())).await?;
            }
            // Must be polled: this is what answers pings and sees the other side close.
            got = socket.recv() => match got {
                None => return Err(Error::new("gone")),
                // One more read sends the answer to the close.
                Some(Ok(Message::Close(_))) => { let _ = timeout(app.times.write, socket.recv()).await; return Err(Error::new("closed")) }
                Some(m) => { m?; heard = Instant::now(); }
            },
        }
    }
}
```

| Tested | Result |
|---|---|
| 40 tasks write 2 000 messages while 20 clients connect | every client gets 1 to 2 000, once and in order |
| 16 MB for a client that is not reading | closed with 4408; connecting again with its last `seq` gives the rest |
| A client that never reads | its task ends after the write timeout |
| A client that answers no ping | gone after `silence`; one that answers stays |
| The token is removed while the stream is open | `Check` closes it with 4401 at once |
| Without `since` | the first `ping` has the newest `seq` |
| `SIGTERM` and Ctrl-C with a stream open | the client gets 1001 `restarting`; the process ends with exit 0 |
| `since` too high, not a number; no session; a failing database | `reset` and 1000; 4400; 4401; 1001 |
| Cookie with another site's `Origin` | 403 before the upgrade |

- `visible` is too simple for moot: the contract sends the set of user ids along with the event.
- `App.times` holds ping, silence and write: 15, 45 and 10 seconds by default, milliseconds in tests.
- A stored event is sent as text, never through `EventBody`, so an event of an older version cannot fail to be read.
- `out.check.push(user_id)` goes into every operation that ends a session or a token.
- Use `stopping.changed()` in the `select!`, not `wait_for`: its value cannot cross an `await` (`Send`).
- Broadcast **before** the writer is free again. After it, two writes can broadcast in the wrong order, and
  `seq <= last` then drops one. An earlier draft with a forced pause at that place failed 3 times out of 3.
- When a client closes, read once more, or the answer to its close is never sent and it sees code 1006.

Stopping. `axum::serve` does not wait for sockets, so `main` does. (The product has a loop of its own in `http::serve`,
because `axum::serve` also waits without end for the headers of a request:
[ADR 0002](../adr/0002-hyper.md). hyper's `GracefulShutdown` does not take a connection with upgrades, so a `JoinSet` holds them.)

```rust
// moot/src/main.rs
let (stop, stopping) = tokio::sync::watch::channel(false);
let app = http::router(App { store: store.clone(), stopping, times: Times::default(), url: std::env::var("MOOT_URL").ok() }).fallback(moot_web::asset);
let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
axum::serve(listener, app)
    .with_graceful_shutdown(async move {
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
        let _ = stop.send(true);
    })
    .await?;
let _ = tokio::time::timeout(Duration::from_secs(8), async {
    while store.listeners() > 0 { tokio::time::sleep(Duration::from_millis(20)).await }
}).await;
```

## The database

```rust
// moot-server/src/store/mod.rs: only this folder names rusqlite
/// An event and who gets it.
#[derive(Debug)]
pub struct Sent {
    pub channel_id: Option<i64>,
    pub user_id: Option<i64>,
    pub body: EventBody,
}

/// An event as it is stored and as every stream sends it.
#[derive(Debug)]
pub struct Frame {
    pub seq: Option<i64>,
    pub channel_id: Option<i64>,
    pub user_id: Option<i64>,
    pub text: String,
}

/// What a write leaves behind.
#[derive(Default)]
pub struct Out {
    pub events: Vec<Sent>,
    /// People who lost a session or a token: their streams look themselves up again.
    pub check: Vec<i64>,
}

#[derive(Debug)]
pub enum Live {
    Event(Frame),
    Check { user_id: i64 },
}

impl Sent {
    pub fn to_channel(channel_id: i64, body: EventBody) -> Self {
        Self { channel_id: Some(channel_id), user_id: None, body }
    }
}

fn migrate(conn: &mut Connection, files: &[&str]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let have = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize;
    if have > files.len() {
        return Err(Error::Other(format!(
            "this data is from a newer moot (version {have}, this one knows {})",
            files.len()
        )));
    }
    for sql in &files[have..] {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", files.len() as u32)?;
    Ok(tx.commit()?)
}

impl Store {
    pub fn open(path: &Path) -> Result<Arc<Self>> {
        Self::connect(path, OpenFlags::empty())
    }

    /// `--demo`: SQLite's `memdb` VFS shares one database in memory between connections.
    pub fn in_memory(name: &str) -> Result<Arc<Self>> {
        Self::connect(Path::new(&format!("file:/{name}?vfs=memdb")), OpenFlags::SQLITE_OPEN_URI)
    }

    fn connect(path: &Path, extra: OpenFlags) -> Result<Arc<Self>> {
        let open = |mode| -> Result<Connection> {
            let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_NO_MUTEX | extra | mode)?;
            c.busy_timeout(Duration::from_secs(5))?;
            c.pragma_update(None, "foreign_keys", true)?;
            Ok(c)
        };
        let mut writer = open(OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        // Answers with the mode it got: `memory` for memdb, and not `wal` on some network shares.
        let mode: String = writer.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if mode != "wal" && extra.is_empty() {
            return Err(Error::Other(format!("SQLite cannot use WAL here (it chose {mode}). Use a local disk.")));
        }
        writer.pragma_update(None, "synchronous", "FULL")?;
        // macOS: `fsync` alone leaves the data in the disk's own cache. Does nothing elsewhere.
        writer.pragma_update(None, "fullfsync", true)?;
        migrate(&mut writer, MIGRATIONS)?;
        let readers =
            (0..READERS).map(|_| open(OpenFlags::SQLITE_OPEN_READ_ONLY).map(Mutex::new)).collect::<Result<_>>()?;
        let live = broadcast::channel(1024).0;
        Ok(Arc::new(Self { writer: Mutex::new(writer), readers, next: AtomicUsize::new(0), live }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Live>> {
        self.live.subscribe()
    }

    /// Open streams.
    pub fn listeners(&self) -> usize {
        self.live.receiver_count()
    }

    /// One transaction. The events put in `out` are stored in it and sent after the commit.
    pub async fn write<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction, &mut Out) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.clone();
        blocking(move || {
            let mut conn = lock(&store.writer);
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut out = Out::default();
            let value = f(&tx, &mut out)?;
            let events = out.events.iter().map(|sent| add_event(&tx, sent)).collect::<Result<Vec<_>>>()?;
            tx.commit()?;
            // Before the writer is free again: otherwise two writes can send in the wrong order,
            // and a stream that skips what it has seen would drop one.
            for live in events.into_iter().map(Live::Event).chain(out.check.into_iter().map(|user_id| Live::Check { user_id })) {
                let _ = store.live.send(Arc::new(live));
            }
            Ok(value)
        })
        .await
    }

    /// One read transaction: everything in it sees the same moment.
    pub async fn read<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.clone();
        blocking(move || {
            let i = store.next.fetch_add(1, Ordering::Relaxed) % READERS;
            let mut conn = lock(&store.readers[i]);
            f(&conn.transaction()?)
        })
        .await
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))?
}
```

```rust
/// Never the newest row: its `seq` is what keeps the next one from being used twice.
pub fn prune_events(tx: &Transaction, before: i64) -> Result<usize> {
    Ok(tx.execute("DELETE FROM events WHERE at < ?1 AND seq < (SELECT max(seq) FROM events)", [before])?)
}

/// What a person typed, as an FTS5 query. Each part becomes a quoted FTS5 string, so `don't`, `a-b`,
/// `NOT` and `*` are text. Between double quotes: a phrase. Else: a word, or the start of one.
pub fn fts_query(typed: &str) -> Option<String> {
    let balanced = typed.matches('"').count() / 2 * 2;
    let mut parts = Vec::new();
    for (i, piece) in typed.split('"').enumerate() {
        if i % 2 == 1 && i <= balanced {
            parts.push(format!("\"{piece}\""));
        } else {
            parts.extend(piece.split_whitespace().map(|w| format!("\"{w}\"*")));
        }
    }
    parts.retain(|p| p.chars().any(char::is_alphanumeric));
    parts.truncate(10);
    (!parts.is_empty()).then(|| parts.join(" "))
}
```

`fts_query` in the code also takes out control characters, because FTS5 stops reading at a NUL and then misses the end of a string (a syntax
error), and takes curly quotes for straight ones.

`MIGRATIONS` is `&[include_str!("../migrations/0001_start.sql"), …]`, all new files run in one transaction, and a test
compares its length with the number of files in the folder. `READERS` is 4. `lock` takes the `Mutex` and goes on after a
panic (`unwrap_or_else(|e| e.into_inner())`): the open transaction was rolled back when it was dropped.

The contract's `messages_fts` table, its three triggers and the `rebuild` work as written there. The query:

```sql
SELECT m.* FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid
WHERE messages_fts MATCH ?1 ORDER BY messages_fts.rowid DESC LIMIT ?2
-- in a test, fails when the index and the table differ:
INSERT INTO messages_fts (messages_fts, rank) VALUES ('integrity-check', 1)
```

With more tables in the query write `CROSS JOIN`: with a plain `JOIN` and a filter on the channel SQLite may start at that, and look up each of
its messages in the index.

Order by `messages_fts.rowid`, and page with `messages_fts.rowid < ?`, not by `m.id`: that sorts every match first (18 ms
instead of 1.4 ms for a word in half of 200 000 messages).

| Tested | Result |
|---|---|
| The handler fails after its insert | neither the message nor the event is stored |
| The second migration is broken | nothing of it is left, the version is the old one |
| The file is from a newer moot | refused |
| A write commits while a read transaction is open | the write does not wait, the read still sees its own moment. This is what `client.boot` needs |
| 500 writes and 500 reads at once | no `SQLITE_BUSY`; about 60 ms in all |
| The database is full (`PRAGMA max_page_count`) | `unavailable`; reads go on, and writes too once there is room |
| A write on a read connection | refused by SQLite |
| `VACUUM INTO` from another connection while the server runs | a whole copy |

- `seq` needs no `AUTOINCREMENT` as long as clean-up keeps the newest row.
- `memdb` answers `memory` to `PRAGMA journal_mode = WAL`. That is fine; for a file it is an error. The name in
  the URI starts with `/`, else each connection gets its own database.
- `Error` is `Api(ApiError)`, `Sql(rusqlite::Error)` or `Other(String)`. It becomes `unavailable` when
  `sqlite_error_code()` is `DatabaseBusy` or `DiskFull`, else `internal`, with the details in the log only.
- rusqlite cannot read a `usize`: read a `u32` or `i64`.
- `e.sqlite_error()` has the extended code as a `NonZero<i32>`: compare `.extended_code.get()` with
  `rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE`.

## The CLI

```rust
// moot/src/cli.rs
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    /// Also an id-or-name: the server takes both as text.
    Text,
    Int,
    /// `format: "unix-ms"`
    Time,
    Bool,
    Choice(Vec<String>),
    List(Box<Shape>),
}

/// The types and enum values in a schema, through `anyOf` (which is how `Option<Enum>` is written).
fn collect<'a>(schema: &'a Value, types: &mut Vec<&'a str>, choices: &mut Vec<String>) {
    types.extend(schema["type"].as_str());
    types.extend(schema["type"].as_array().into_iter().flatten().filter_map(Value::as_str));
    choices.extend(schema["enum"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
    for s in schema["anyOf"].as_array().into_iter().flatten() {
        collect(s, types, choices);
    }
}

/// `None`: it cannot be typed on a command line. A test keeps such a field out of the table.
fn shape(schema: &Value) -> Option<Shape> {
    let (mut types, mut choices) = (Vec::new(), Vec::new());
    collect(schema, &mut types, &mut choices);
    types.retain(|t| *t != "null");
    types.sort();
    types.dedup();
    if schema["format"] == "unix-ms" || schema["anyOf"][0]["format"] == "unix-ms" {
        return Some(Shape::Time);
    }
    Some(match types.as_slice() {
        ["string"] if !choices.is_empty() => Shape::Choice(choices),
        ["string"] | ["integer", "string"] => Shape::Text,
        ["integer"] => Shape::Int,
        ["boolean"] => Shape::Bool,
        ["array"] => match shape(&schema["items"])? {
            s @ (Shape::Text | Shape::Int | Shape::Choice(_)) => Shape::List(Box::new(s)),
            _ => return None,
        },
        _ => return None,
    })
}

fn arg(name: &str, schema: &Value, required: bool, place: Option<usize>) -> Option<Arg> {
    let shape = shape(schema)?;
    let mut a = Arg::new(name.to_string()).required(required && shape != Shape::Bool);
    if let Some(help) = schema["description"].as_str() {
        a = a.help(help.replace('\n', " "));
    }
    let (one, many) = match shape {
        Shape::List(s) => (*s, true),
        s => (s, false),
    };
    a = match one {
        Shape::Bool => a.action(ArgAction::SetTrue),
        Shape::Int => a.value_parser(|s: &str| s.parse::<i64>().map(Value::from)),
        Shape::Time => a.value_parser(|s: &str| crate::time::parse(s, moot_server::store::now()).map(Value::from)),
        Shape::Choice(values) => a.value_parser(PossibleValuesParser::new(values).map(Value::from)),
        _ => a.value_parser(|s: &str| Ok::<_, std::convert::Infallible>(Value::from(s))),
    };
    if many {
        a = a.action(ArgAction::Append);
    }
    Some(match place {
        Some(i) if many => a.index(i + 1).num_args(1..),
        Some(i) => a.index(i + 1),
        None => a.long(kebab(name)).value_name(name.to_string()),
    })
}

pub fn commands(mut root: Command) -> Command {
    for op in OPS {
        let Some((noun, verb)) = op.id.split_once('.') else { continue };
        if root.find_subcommand(noun).is_none() {
            root = root.subcommand(Command::new(noun).subcommand_required(true).arg_required_else_help(true));
        }
        root = root.mut_subcommand(noun, |c| c.subcommand(command(op, verb)));
    }
    root
}
```

- `command(op, verb)` makes one `arg` for each of the schema's `properties`, with the row's `positional` as places, the
  summary as `about` and the example as `after_help`.
- Read the input back by the same `Shape`: `get_flag(name)` for `Bool`, `get_many::<Value>(name)` for `List`,
  `get_one::<Value>(name)` for the rest. Every value is a `serde_json::Value` already. Leave out what is not there.

The time type, and its text on the command line. No date library is needed for this one form:

```rust
// moot-api/src/types.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
#[schemars(inline, extend("format" = "unix-ms"))]
pub struct Time(pub i64);
```

```rust
// moot/src/time.rs
const DAY: i64 = 86_400_000;

/// Days since 1970-01-01, and back (Howard Hinnant's civil calendar).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, doy) = (y.div_euclid(400), (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1);
    let yoe = y.rem_euclid(400);
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// `2026-03-12` (midnight UTC), `3d` or `12h` (ago), or Unix milliseconds.
pub fn parse(s: &str, now: i64) -> Result<i64, String> {
    let ago = |n: &str, unit: i64| n.parse::<u32>().ok().map(|n| now - i64::from(n) * unit);
    let date = || {
        let mut p = s.splitn(3, '-').map(|p| p.parse::<u32>().ok().map(i64::from));
        let (y, m, d) = (p.next()??, p.next()??, p.next()??);
        let n = days(y, m, d);
        (s.len() == 10 && civil(n) == (y, m, d)).then_some(n * DAY) // Not 2026-02-30.
    };
    s.strip_suffix('d')
        .and_then(|n| ago(n, DAY))
        .or_else(|| s.strip_suffix('h').and_then(|n| ago(n, 3_600_000)))
        .or_else(|| s.parse().ok())
        .or_else(date)
        .ok_or_else(|| "write a date (2026-03-12), or how long ago (3d, 12h)".into())
}

/// `2026-03-12 14:30Z`
pub fn show(ms: i64) -> String {
    let ((y, m, d), min) = (civil(ms.div_euclid(DAY)), ms.rem_euclid(DAY) / 60_000);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}Z", min / 60, min % 60)
}
```

`show` is for the tables the CLI prints; the program only tested it.

One test runs the example of every row through this, and checks that every field has a `Shape`. Call
`Command::debug_assert()` in it: it finds two arguments with one name.

```rust
// moot/src/main.rs
let client = reqwest::Client::builder()
    .timeout(Duration::from_secs(30))
    // A redirect could carry the token somewhere else.
    .redirect(reqwest::redirect::Policy::none())
    .build()
    .map_err(|e| failed(1, "internal", e))?;
let mut req = client.post(format!("{}/api/v1/{op}", server.trim_end_matches('/'))).json(input);
if let Some(token) = token {
    req = req.bearer_auth(token);
}
```

- Print with `writeln!` and ignore the error. `println!` panics when the reader is gone (`moot user list | head -1`).
- Do not use `allow_hyphen_values`: with it, `--thred=1` is posted as a message. Without it clap says
  `a similar argument exists: '--thread'`. Text that starts with `-` goes after `--`.
- Ids and names go to the server as text, so `7`, `general` and `#general` need no work here.

### `moot watch`

`connect_async(request)` of tokio-tungstenite, with the `Authorization` header on a request from `into_client_request()`. Checked on
macOS:

- `wss://` works with `rustls-tls-native-roots`: a WebSocket through a TLS proxy to moot, open for 40 s. A certificate that nobody
  trusts is refused (`UnknownIssuer`). rustls finds its crypto by itself, because aws-lc-rs is the only one that is compiled in.
- It does not ask the same lists as reqwest: this one follows `SSL_CERT_FILE`, and reqwest asks the system (macOS: the keychain).
- It has no time limit of its own, also not for connecting: `timeout` around it and around each `next()`.
- Reading answers the pings; no code is needed for it.
- It does not use `HTTPS_PROXY`, which reqwest does.

## Secrets

There are no passwords: [passkeys.md](passkeys.md).

- A secret: `getrandom::fill(&mut [0u8; 32])?`, then `URL_SAFE_NO_PAD.encode(…)`. Stored: `Sha256::digest(secret)`.

## Web Push

```rust
// moot-server/src/push_protocol.rs
use web_push_native::{
    Auth, WebPushBuilder,
    jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair},
    p256::PublicKey,
};

/// For `pushManager.subscribe({ applicationServerKey })`.
pub fn public_key(private: &str) -> Result<String, ApiError> {
    Ok(URL_SAFE_NO_PAD.encode(key(private)?.public_key().public_key().to_bytes_uncompressed()))
}

pub fn request(private: &str, contact: &str, sub: &Subscription, body: &str) -> Result<Request<Vec<u8>>, ApiError> {
    let decode = |s: &str, what| URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).map_err(|_| bad(what));
    let ua = PublicKey::from_sec1_bytes(&decode(&sub.p256dh, "p256dh")?).map_err(|_| bad("p256dh"))?;
    let auth: Auth = decode(&sub.auth, "auth")?.try_into().map_err(|_| bad("auth"))?;
    let endpoint = sub.endpoint.parse().map_err(|_| bad("endpoint"))?;
    let mut req = WebPushBuilder::new(endpoint, ua, auth)
        .with_vapid(&key(private)?, contact)
        .build(body)
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
    // Without it a phone that sleeps may get the message much later.
    req.headers_mut().insert("urgency", HeaderValue::from_static("high"));
    Ok(req)
}
```

The time to live is 12 hours. Both hosts use `p256::ecdsa::SigningKey::try_generate()` for the 32-byte private key, once per workspace.
`ES256KeyPair::from_bytes` reads the same bytes as before. `contact` was
an `https://` URL in the test; `mailto:` was not tried. The test decrypts the body with the browser's key and checks the
signature.

What M4-03 found when it sent them, with `reqwest`:

- Give `reqwest` the endpoint as it is stored, with the headers and the body of the request above. The check of the host in
  `push.subscribe` reads it with `reqwest::Url` too: two parsers can see two hosts in one address.
- Browsers give the keys without `=`, so the decoder takes none.
- No redirects (`redirect::Policy::none()`), and `without_url()` on an error before it goes to the log: whoever knows an endpoint can
  send there.
- Google and Mozilla answer 404 or 410 to a made-up endpoint, over TLS with a signature as above. A real subscription was not tried.

## The web app in the binary

```rust
// moot-web/build.rs, with #![allow(clippy::unwrap_used)]
fn main() {
    let dist = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("ui/dist");
    // A watched path that is missing counts as changed on every build.
    let _ = fs::create_dir_all(&dist);
    println!("cargo:rerun-if-changed={}", dist.display());
    println!("cargo:rerun-if-changed=build.rs");

    let mut files = Vec::new();
    walk(&dist, &mut files);
    files.sort();
    for file in &files {
        println!("cargo:rerun-if-changed={}", file.display());
    }

    let mut table = String::from("pub static ASSETS: &[(&str, &str, bool, &[u8])] = &[\n");
    for file in &files {
        // `npm run build` writes app.js.gz next to app.js. Only the small one goes in.
        let gz = PathBuf::from(format!("{}.gz", file.display()));
        if file.extension().is_some_and(|e| e == "gz") {
            continue;
        }
        let rel = file.strip_prefix(&dist).unwrap().to_string_lossy().replace('\\', "/");
        table.push_str(&format!(
            "    ({:?}, {:?}, {}, include_bytes!({:?})),\n",
            format!("/{rel}"),
            content_type(file),
            gz.exists(),
            if gz.exists() { &gz } else { file }
        ));
    }
    table.push_str("];\n");
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("assets.rs"), table).unwrap();
}
```

```rust
// moot-web/src/lib.rs, with include!(concat!(env!("OUT_DIR"), "/assets.rs"));
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; font-src 'self'; \
connect-src 'self'; media-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

fn find(path: &str) -> Option<&'static (&'static str, &'static str, bool, &'static [u8])> {
    // build.rs sorts by file path, which is not the order of the served paths: scan.
    ASSETS.iter().find(|(p, ..)| *p == path)
}

pub async fn asset(method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = uri.path();
    let Some((name, kind, gzip, bytes)) = find(path).or_else(|| {
        // A missing hashed file is a 404: index.html there would be cached as a script.
        (!path.starts_with("/assets/")).then(|| find("/index.html")).flatten()
    }) else {
        return if ASSETS.is_empty() { Html(NOT_BUILT).into_response() } else { StatusCode::NOT_FOUND.into_response() };
    };
    let cache = if name.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mut res = (*bytes).into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    res.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    if *gzip {
        res.headers_mut().insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    res
}
```

The binary adds it: `moot_server::http::router(app).fallback(moot_web::asset)`.

- `walk` lists the files below a folder. `content_type` maps an extension to a type; do not forget
  `"webmanifest" => "application/manifest+json"`.
- `npm run build` writes `app.js.gz` beside `app.js`; only the packed one is embedded. Tested: the bytes a client unpacks are
  the file, and Chromium and WebKit open the app and a dialog with no report from the policy.
- `create_dir_all` matters: Cargo rebuilds on every run while a watched path is missing.

## `config.toml`

As `moot-server/src/settings.rs` uses it. `toml` 1.2.3 without serde: `parse` reads, `std` gives its error `std::error::Error`. Leave `serde`, `display` and `unbounded` out. The last one is
what lets 100,000 open brackets use up the stack. In the program it is 5 crates: `toml`, `toml_datetime`, `toml_parser`, `serde_spanned`, `winnow`.

```rust
let (table, broken) = DeTable::parse_recoverable(text);   // both: what it could read, and every mistake
for (key, value) in table.into_inner() {
    let at = key.span().start;                            // a byte in `text`: count the line ends before it
    match value.get_ref() {
        DeValue::String(text) => …,
        DeValue::Integer(number) if number.radix() == 10 => number.as_str(),   // else 0x10 becomes 10
        _ => …,
    }
}
```

- After a mistake the reader goes on and makes something of the broken line. Pass over each key on a line that has an error.
- `e.message()` is a sentence of the library, with no text out of the file: "invalid float, expected nothing" for a value without quotes. So
  show a good line beside it.
- Everything behind `[section]` is inside that table.
- `strsim` 0.11.1: `damerau_levenshtein` finds typing mistakes, `jaro_winkler` words that begin alike. Neither is enough alone for `log_level` or
  `upload`: look also whether one is a part of the other. It was in the program already, through clap.

## The log

As `moot-server/src/log.rs` uses it ([ADR 0009](../adr/0009-log.md)).

`tracing` 0.1.45, MIT, only `std` and `release_max_level_warn`. axum, rmcp and webauthn-rs bring it in any case.

```rust
impl tracing::Subscriber for Libraries {
    fn enabled(&self, about: &Metadata<'_>) -> bool { about.is_event() && *about.level() <= Level::WARN }   // `<=`: ERROR is the smallest
    fn max_level_hint(&self) -> Option<LevelFilter> { Some(LevelFilter::WARN) }    // else it asks `enabled` for each `trace!`
    fn event(&self, event: &Event<'_>) { … event.metadata().target() … }          // never `event.record`: that has the words
    …
}
tracing::subscriber::set_global_default(Libraries)   // once for a process, before anything else speaks
```

- `release_max_level_warn` takes all below `warn` out of every crate when `debug_assertions` are off. One crate that says it is enough. A dev build has them.
- `target()` is the path of the module, `&'static str`, and `line()` is there for each event of the macros. `file()` has the folder of the builder.
- What a library says through the crate `log` (`tungstenite`, `rustls-platform-verifier`) does not come here without `tracing-log`, and that takes its words along.
- `std::panic::set_hook` hears a panic on every thread, also one that tokio catches. `info.payload()` is a `&'static str` only when the text
  stands in the code as it is; one that was put together is a `String`.

`rustix` 1.1.7, Apache-2.0 or MIT, features `fs`, `param` and `process`: ADR 0009 accepts it for opening logs (`OFlags::NOFOLLOW | OFlags::NONBLOCK` with `OpenOptionsExt::custom_flags`), the free disk (`statvfs`), CPU time on Linux (`clock_ticks_per_second`) and the limit of open files (`getrlimit`, `setrlimit`).
`statvfs` gives the blocks available to this user in `f_bavail`, in units of `f_frsize`. In `Rlimit`, `None` means unlimited. Raise only `current`, never `maximum`.

What is generic over each query of the store is in the program some hundred times. `task_local!`'s `sync_scope` there, and a second branch without
it, made the program 2 MB larger; a `thread_local!` with a guard does the same work without that.

`clippy.toml` has `disallowed-macros` and `disallowed-methods`. Both count in tests and in build scripts too, so those few places have an `#[allow]`.

## Build numbers

| | |
|---|---:|
| Clean release build | 22 to 26 s on 18 cores, 184 s of CPU |
| Release build after a change in `moot-server` | 9 s |
| Clean dev build | 13 s |
| Dev build after a change in a handler | 0.8 s |
| Release binary, web app almost empty | 10.8 MB, 4.9 MB with gzip |
| Release binary of 0.8.0 so far, with the web app and the log | 18.1 MB |
| Libraries it links on macOS | only the system's (`otool -L`) |
| Packages compiled in | 235 |
| Memory after a few calls | 13 MB |

Measured on an earlier draft of about the same size: rows 2 to 4.

## More things that went wrong

| What | Do |
|---|---|
| `allow-unwrap-in-tests` does not cover helper functions in `tests/*.rs` | put `#![allow(clippy::unwrap_used, clippy::panic)]` at the top of the file |
| tokio-tungstenite 0.30 is the newest | stay on 0.29 until axum moves, or two versions are compiled |
| `rustls` needs `aws-lc-sys`, which compiles C | the build machine needs a C compiler; SQLite needs one too |
| With the real times, the test of a silent client takes a minute | `App.times`, above |
| A test server on a fixed port talks to someone else's server | bind to `127.0.0.1:0` and read the address back |

## Not checked

| What | Why it matters |
|---|---|
| Windows | nothing was built there. On Linux with musl all of it builds, with `musl-tools` for `aws-lc-sys` and SQLite, which are C. The speed budgets held there too (arm64, December 2026) |
| Any Rust below 1.100.1 | `rust-version` is not proven for older ones |
| 4429, and the reason `deactivated` | not written |
| Events for members of a channel only | `visible` handles private events only |
| `field` in the error for a wrong type or a missing field | serde does not give it |
| A browser on HTTPS, `X-Forwarded-Proto`, a proxy in front | needs HTTPS |
| Uploads, downloads, `/hooks/{token}`, outgoing webhooks, 4 hashes at a time | not written |
| A push that a real browser gets | made-up endpoints were refused as they should be; the owner tries a real one before 0.6.0 |
| Real browsers; Claude and other MCP apps | only the clients named above |
| Power loss | `synchronous = FULL` and `fullfsync` are set (3.0 ms a commit, 4.1 ms at the 95th percentile); nobody pulled a plug |
| The lock file, the copy before a migration, rate limits, `presence` | not written |

Not in v1: an output schema per MCP tool.
