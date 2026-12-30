# MCP and a reply that comes later

Checked 30 December 2026 against the [MCP 2026-07-28 release](https://github.com/modelcontextprotocol/modelcontextprotocol/releases/tag/2026-07-28),
[rmcp 3.17.0](../../Cargo.lock#L3002-L3005) and moot at `bea7556b`.

**A local agent can leave after posting and ask for replies when it runs again.** It needs a client that can call tools,
not a callback address. The replay comes from moot, not MCP. This works for [thread replies](../design/contract.md#message)
today. Neither a component catalogue nor a structured form answer is in [the operation table](../../crates/moot-api/src/ops.rs).

## What the agent can discover

- **Tools.** [server/discover](https://modelcontextprotocol.io/specification/2026-07-28/server/discover) reports protocol versions,
  server identity and capabilities, not a component version. [rmcp supplies it](https://github.com/modelcontextprotocol/rust-sdk/blob/e447c074e8391165a9dc4e4c6ce27768cb9f3696/crates/rmcp/src/handler/server.rs#L489-L512).
  [moot advertises only tools](../../crates/moot-server/src/mcp.rs#L141-L192). `tools/list` gives names, descriptions and
  [input schemas](../../crates/moot-server/src/mcp.rs#L59-L82); the [one-hour public cache hint](../design/contract.md#for-agents) is for that list.
  A read operation could return the catalogue, its version and component schemas as data via
  [tools/call](https://modelcontextprotocol.io/specification/2026-07-28/server/tools#structured-content).
  Ordinary moot results carry [both JSON text and `structuredContent`](https://github.com/modelcontextprotocol/rust-sdk/blob/e447c074e8391165a9dc4e4c6ce27768cb9f3696/crates/rmcp/src/model.rs#L4429-L4437).
- **Optional resources.** A server advertising [resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources)
  could list a versioned URI with `resources/list` and serve JSON text with `resources/read`. The host decides whether the agent sees it.
  [rmcp has handlers](https://github.com/modelcontextprotocol/rust-sdk/blob/e447c074e8391165a9dc4e4c6ce27768cb9f3696/crates/rmcp/src/handler/server.rs#L549-L606);
  moot implements neither those nor the subscription filter.
- **Live hints only.** `listChanged` concerns a list; [resources.subscribe](https://modelcontextprotocol.io/specification/2026-07-28/server/resources#subscriptions) permits updates for watched URIs.
  [subscriptions/listen](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions) acknowledges the accepted filters.
  `notifications/resources/updated` names a URI to reread, not an answer. Disconnect ends the subscription.
  [This release](https://modelcontextprotocol.io/specification/2026-07-28/changelog) replaced `resources/subscribe` and removed HTTP stream replay.

## Who answers

[Form elicitation](https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#form-mode-elicitation-requests) asks the **MCP client's user** for flat fields, not another member in a moot channel.
It requires client support for the mode. Before completing a call, the server can return `input_required` with `elicitation/create`.
The client may [retry that call](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr#basic-workflow) with `inputResponses` and any `requestState` echoed unchanged.
There is no promised retry or second result to an already completed send.
[URL mode](https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#url-mode-elicitation-requests) sends that user elsewhere; the inputs stay outside the MCP client.
[rmcp models this exchange](https://github.com/modelcontextprotocol/rust-sdk/blob/e447c074e8391165a9dc4e4c6ce27768cb9f3696/crates/rmcp/src/model/mrtr.rs#L16-L27).
Its [older direct request helper](https://github.com/modelcontextprotocol/rust-sdk/blob/e447c074e8391165a9dc4e4c6ce27768cb9f3696/crates/rmcp/src/service/server.rs#L1047-L1052) requires a [feature moot omits](../../Cargo.toml#L29) and rejects this protocol version.

## A round trip without a callback

1. At [`/<workspace>/mcp`](../design/contract.md#for-agents), save the `seq` from [`event_list` with no `since`](../../crates/moot-server/src/ops/event.rs#L7-L23)
   **before** sending, so even an immediate reply is covered. Call [`message_send`](../design/contract.md#message) with a fresh `nonce`
   (reuse it for a retry), save the returned root `id` and channel, then stop.
2. A person replies in moot under their own identity. On return the agent uses its workspace token to call `event_list` with `since` set to the saved `seq`.
   Match [`message.created`](../design/contract.md#stored-events) by [`data.message.thread_id`](../../crates/moot-api/src/types.rs#L694-L704) equal to the root id.
   After processing each [page](../../crates/moot-api/src/event.rs#L46-L63), save its `seq` even if empty; repeat while `truncated`.
   [Current membership governs replay](../../crates/moot-server/src/store/events.rs#L159-L184).
3. Events [older than 30 days can be removed](../design/contract.md#what-is-removed). On `reset`, call `client_boot` for a new starting point,
   then reread the accessible thread with [`message_list`](../design/contract.md#messagelist). An empty reset page does not mean nobody answered.

**Still for moot:** catalogue compatibility, who can submit or read an answer, how to identify it across retries, and what remains readable
after reset. To work this way, a submission would need [an operation and stored event](../architecture.md#the-one-rule-operations-in-events-out)
linking the answer to its question, and a way to read the saved answer. What starts the local agent again is outside that exchange.
