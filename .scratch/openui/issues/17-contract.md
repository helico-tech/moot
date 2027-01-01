# Which operations and events carry the message lifecycle?

```text
Type: grilling
Label: wayfinder:grilling
Status: open
Blocked by: 07, 08, 13, 14, 15, 16, 19
```

- [How should writers update one live message?](07-live-writes.md)
- [How does an answer reach the right integration?](08-delivery.md)
- [How do authors discover a compatible document format?](13-discovery.md)
- [How can people author and preview documents without slowing down chat?](14-composer.md)
- [What text represents a structured message outside the conversation?](15-text.md)
- [What limits keep documents safe and chat responsive?](16-limits.md)
- [What exactly can an author put in a versioned message document?](19-document-schema.md)

## Question

Which existing operations and events can grow compatibly and which need new rows? Set inputs, outputs, errors, repeat behaviour, rights, author and channel checks and event audiences. Walk the same send, update, read, submit and delete examples through web, HTTP, CLI and MCP. Decide what existing incoming and outgoing webhooks support and what remains unchanged. How does a caller explicitly confirm a consequential choice on each surface, and how is a stale confirmation rejected without blocking an answer after an unrelated progress update?

Specify the `server.info` capability fields, the discovery and validation queries, and the shared error extension. Distinguish invalid author input, unsupported formats or kinds and unavailable operations. How can an author validate references to existing files or messages without gaining access to anyone else’s data? Show how the compact MCP input description preserves full server validation and CLI support.

When a format becomes read-only for new documents, what happens to an active live writer, corrections, outstanding retries and open questions? Check compatibility against the existing API promises.

Trace a delayed write from before an interruption arriving after resume with unchanged content. How do lifecycle transitions guard against stale requests, including after receipts expire? Specify how a signal that the writer is still working differs from a document change.

For the [native JSON document](06-technology.md), specify how the generated CLI accepts nested objects without changing ordinary text arguments. Today [the argument generator](../../../crates/moot/src/args.rs) skips objects and arrays of objects. Check a nested example against the generated CLI, MCP schema and web types.

For [How can people author and preview documents without slowing down chat?](14-composer.md), specify how an ordinary text edit carries the revision it started from, and what the conflict returns so that the author can compare. What happens to a caller that sends no revision? Show how a reader gets the shared source for View document without private or server-only facts.

For [What text represents a structured message outside the conversation?](15-text.md), name the marker that a document exists and the way to ask for the document. Say what events and outgoing webhooks carry on a live update. Keep the names and counts of a message unchanged by a live update, although a correction works them out again: what happens to a name that a live update added?

Add the buckets and bounds from [What limits keep documents safe and chat responsive?](16-limits.md) to the operation rows, and say how a follower tells combined live updates from a missed event.

For [What exactly can an author put in a versioned message document?](19-document-schema.md), specify how a write says that a question was only reworded, and how an author opens a new question that started closed.
