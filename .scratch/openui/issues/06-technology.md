# Where, if anywhere, should moot use OpenUI?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 01, 04
```

- [What can moot reuse from Thesys OpenUI?](01-openui.md)
- [What belongs to a message document?](04-document.md)

## Question

Compare adopting OpenUI, using selected parts as an adapter and using only moot-native components. Which representation is authoritative, what can the server validate and what can be replaced without rewriting message history? Should compact generated input and deterministic structured input coexist? Weigh maintenance, licensing, dependency cost and the consequences for an ADR.

## Answer

Use moot-native components. The authoritative [message document](04-document.md) is a versioned JSON tree with named properties and ordered children. Scripts and models send the same structured input. Ordinary Markdown stays shorthand for one passage. Moot does not ship OpenUI or accept OpenUI Lang as a second document format.

### From author to reader

- **Contract.** Define the document types in Rust in `moot-api`. Derive the public schema and web types through the existing OpenAPI pipeline. The catalogue describes those types, not a second set of React property definitions.
- **Acceptance.** Rust checks the resulting tree before saving it: supported version, component kinds, properties, allowed children, identities and limits. The server also checks references such as whether an inline file belongs to this message. Reject invalid input rather than repairing it or evaluating expressions. A successful preview is not proof of acceptance.
- **Rendering.** Map components directly to moot's React primitives. Moot owns focus, draft continuity and submissions. A reader renders data without running author-supplied behaviour or fetching external data. For example, an Approve button offers an answer to a [message question](05-audience.md); it does not contain a deployment command.
- **History.** Replacing the renderer, authoring tools or model must not require rewriting old messages. A reader needs the saved tree and the meaning of its version, not the original prompt, a parser's repairs or the order of arguments in a JavaScript library.

### Why not OpenUI?

[The OpenUI research](01-openui.md) found local React rendering and a streaming parser, but no ready-made Rust validator for the language. Adopting it would leave moot maintaining a strict subset and checking agreement with a parser that can repair input and evaluate defaults. Using only its renderer would still require adapters and reconciling its state and actions with moot's own. Native rendering costs us the component mapping, but keeps one set of interaction rules.

The MIT licence permits reuse with the required notices. The React package would add Zod, observability and development tools. Install telemetry and development scripts loaded from a CDN need review against moot's self-hosting and script policies. Bundle size and runtime cost were not measured.

### When to reconsider

If representative model runs show a material cost in tokens, invalid documents or streaming delays, compare compact authoring syntax with direct JSON. An optional adapter could translate before submission. Removing it must leave every message readable and editable. Do not build one now.

The implementation plan should call for an ADR on the durable document contract and why it is independent of the renderer. No new dependency is proposed. Adopting an OpenUI package later would require a dependency ADR.
