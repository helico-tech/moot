# How do authors discover a compatible document format?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 03, 12
```

- [What can an MCP client discover and receive without a callback?](03-mcp.md)
- [Which native components earn a place in the catalogue?](12-catalogue.md)

## Question

How does a script or model learn the available components, required properties, valid combinations, examples and supported versions without loading an entire catalogue for every call? Set the source of truth for schemas and examples, negotiation, actionable validation errors and what happens when a reader or server predates a component. Cover HTTP, CLI, web and MCP from the same operation table.

## Answer

An ordinary Markdown post needs no discovery call. A program that understands the server’s document format can send a structured document directly. An unfamiliar agent should be able to discover, check and send one using ordinary MCP tools, without a shell, SDK, optional resources or client extensions.

### Finding the catalogue

- **`server.info`** advertises document support, readable and writable format versions, the preferred writable version, catalogue revision and related capabilities such as live updates and submissions. This public information does not disclose workspace limits or grant permission to act. Do not infer it from the moot release number.
- **`message.describe_document`** is a workspace query with the `read` right. By default give a short overview of versions, kinds and capabilities. Let a caller go straight to selected kinds for properties, constraints, allowed children, examples and schemas. Offer the complete versioned catalogue and document schema for generators and offline tools.
- **`message.validate_document`** is a read-only check, not a reservation or a post. Share the write path’s document validation: version, structure, properties, composition, identities, references, question fields, views and applicable limits. No message, event, notification, submission or live writer is created. Check again on write because permissions, attachments and the target may have changed.

These operation names are provisional. Generate HTTP, CLI and MCP from the same operation rows. In the web app, use them in the [advanced authoring experience](14-composer.md). The public OpenAPI document remains available without workspace access.

For example, an agent can ask `message_describe_document` for just `status`, `steps` and `question`, request the deployment recipe if useful, then send the approval directly or check it first with `message_validate_document`. A script with a known compatible document needs neither call. There is no handshake before a post or a progress tick.

Discovery describes what the server supports, not what the caller may do. Show the same component definitions to read-only and writing tokens. Report applicable workspace limits through discovery and validation, separately from public definitions. Check token rights, channel access and [question eligibility](05-audience.md) when acting. External permissions remain the integration’s responsibility.

### One contract, different amounts of detail

Use the [Rust definitions](06-technology.md) and catalogue descriptions to generate JSON Schema, OpenAPI, web types, component reference and discovery results. Document rules that JSON Schema cannot express next to their validation and tests. The CLI and MCP currently use [inline input schemas](../../../crates/moot-api/src/ops.rs). Advertise a compact outer document shape in MCP with a pointer to discovery rather than repeating the entire recursive catalogue in every tool. Accept the same structured input and enforce the full contract on every surface.

Offer versioned, tested JSON examples on demand: a single component or a complete recipe. Include deployment approval, a working agent, a workshop report and an offsite poll. Exercise examples against the demo where applicable. These are examples, not server-side templates.

### Choosing and reusing a format

Every structured document declares its format version, starting at `1`. Ordinary Markdown needs no version. The format is independent of the moot release, the HTTP API version and [the revision of an individual message document](07-live-writes.md).

| Change | What changes with it |
|---|---|
| Add a kind, chart view, field kind or compatible optional property | Catalogue revision. Existing valid documents keep their meaning. |
| Remove a kind, change a property’s meaning or require a previously optional property | Document format version and catalogue revision. Keep the old reading rules. |
| Correct a message or append a progress update | That document’s revision, not the catalogue or format. |

Choose a mutually supported writable version and check the required kinds, properties and capabilities. A version match alone does not guarantee every addition is available. The server rejects unsupported input; it never silently downgrades a document.

Treat the catalogue revision as an opaque identifier. Change it when the advertised definitions or capabilities change. An application can reuse public definitions indefinitely for the same server, format version and unchanged catalogue revision. When a component or property is rejected, refresh stale definitions and reconsider the document rather than blindly retrying. This does not change [HTTP cache rules](../../../docs/design/contract.md#requests-and-answers) or allow reuse of private responses, workspace limits, permissions or submissions as public data.

### When versions differ

- **Older server.** If `server.info` lacks document support or the correct workspace endpoint returns `no_operation` for discovery, do not assume support. Only use a simpler alternative the author explicitly chose. A chart might become a Markdown table. Never turn a private questionnaire into a request for public replies, or make ordinary text look like a working approval. Without a safe alternative, stop before posting.
- **Unknown component in a known format.** Preserve reading order and show a placeholder where content cannot be understood. Keep reliable surrounding content and attachments accessible. Offer reload or update guidance. Do not offer an answer if the question, choices or required context are not fully understood. Editing must never silently discard unknown content.
- **Unknown format.** Do not interpret the tree. Show a [safe textual representation](15-text.md) and keep the message’s attachments available.
- **Older stored document.** A server may read versions 1 and 2 while accepting only version 2 for new documents. Keep version 1 messages, files and submission history readable. Existing open questions remain answerable under their original terms and access checks. Upgrade by deliberate replacement or migration, never just by opening a conversation. [Which operations and events carry the message lifecycle?](17-contract.md) must cover active writers when a format stops accepting new documents.

### Diagnostics

Keep the existing error code, field and actionable sentence. Add a bounded list of independent issues where possible, with JSON Pointer paths, stable reasons and useful details such as component identity or an allowed range. For example, identify the invalid total at `/components/2/children/1/total` rather than reporting only `document`. Use the same diagnostics for validation and writes, including the web editor and MCP tool errors. Never silently repair, discard or reinterpret invalid components.
