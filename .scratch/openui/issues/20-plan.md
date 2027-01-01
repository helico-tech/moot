# What should moot build first, and how does each part ship?

```text
Type: grilling
Label: wayfinder:grilling
Status: claimed
Assignee: Arjan van Wieringen
Blocked by: 16, 17, 18, 19
```

- [What limits keep documents safe and chat responsive?](16-limits.md)
- [Which operations and events carry the message lifecycle?](17-contract.md)
- [What must survive a restart or missed updates?](18-recovery.md)
- [What exactly can an author put in a versioned message document?](19-document-schema.md)

## Question

Divide the work into milestones that each leave something useful and can be released alone. Where do they stand in the [queue](../../../work/queue.md) relative to 1.0.0? For each give its stories, acceptance checks, documentation and what a server of the version before does with it. Which ADRs are needed, and what has to change in [the vision](../../../docs/vision.md) and the design pages?
