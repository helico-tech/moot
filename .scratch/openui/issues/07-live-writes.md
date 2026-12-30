# How should writers update one live message?

```text
Type: grilling
Label: wayfinder:grilling
Status: open
Blocked by: 02, 04
```

- [How do published protocols update a live message?](02-update-precedents.md)
- [What belongs to a message document?](04-document.md)

## Question

What does an author send to replace a document, change one component or stream text and rows? Decide how a retry, a late progress tick after completion, concurrent edits and an interrupted stream affect the visible and durable result. Which changes are corrections? Specify what a reconnecting reader needs, including after event reset, and whether streaming requires a separate protocol. If a form disappears and returns under the same identity while a reader is offline, how does the reader know not to restore the old draft?
