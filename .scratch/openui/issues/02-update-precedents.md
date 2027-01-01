# How do published protocols update a live message?

```text
Type: research
Label: wayfinder:research
Status: resolved
Assignee: Arjan van Wieringen
```

## Question

How do Slack's message update and streaming APIs and the A2UI specification address whole replacements, targeted changes and incremental text? Trace a progress tick and an interrupted answer. What do the specifications actually guarantee about identity, ordering, retries, stale writes, finalisation and recovery? Separate documented guarantees from gaps; do not choose a protocol for moot.

## Answer

Slack distinguishes ordinary edits from streams. A stream can append text or update a task by ID. If the writer disappears, Slack finalises the partial message ten minutes after the start and marks unfinished tasks as errors. A2UI 1.0 instead replaces component definitions by ID or data at a path. It depends on ordered delivery and does not specify durable chat history or a resume cursor.

Neither example settles whether a late tick can overwrite a final result or a retried append can duplicate text. Moot still needs explicit rules for those cases.

[Updating a live message — Slack and A2UI examples and sources](https://github.com/helico-tech/moot/blob/c97e083fefbdc78ec15f144d0b9ebb3b4f3ac1b8/docs/references/live-message-protocols.md)
