# What limits keep documents safe and chat responsive?

```text
Type: grilling
Label: wayfinder:grilling
Status: open
Blocked by: 07, 08, 12
```

- [How should writers update one live message?](07-live-writes.md)
- [How does an answer reach the right integration?](08-delivery.md)
- [Which native components earn a place in the catalogue?](12-catalogue.md)

## Question

What should the server accept, reject or throttle, and what must the renderer enforce independently? Set measurable bounds for size, depth, rows, links, media, controls and update rate. Account for replay, fan-out and slow clients. How will we measure rendering cost and check reading position and focus in a long conversation while live rows change height? Keep user-supplied content distinct from trusted moot controls and instructions to agents. Define failure behaviour when an update exceeds a limit.

For [How do authors discover a compatible document format?](13-discovery.md), bound the number and size of diagnostics, and specify how to expose applicable limits separately from reusable catalogue definitions. Check the size of the MCP tool list and of selected and complete discovery results for an agent without a shell.

For [How can people author and preview documents without slowing down chat?](14-composer.md), check that local validation and preview keep up with typing in a document at the size limit. What may drafts use in browser storage, and what does the author see when it is full?

For [What text represents a structured message outside the conversation?](15-text.md), set limits that guarantee the derived text of an accepted document fits without being cut. Measure the cost of deriving and indexing it again on every live update.
