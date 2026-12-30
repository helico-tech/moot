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
