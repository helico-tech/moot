# How does an answer reach the right integration?

```text
Type: grilling
Label: wayfinder:grilling
Status: open
Blocked by: 03, 05
```

- [What can an MCP client discover and receive without a callback?](03-mcp.md)
- [Who can act on a message and see each answer?](05-audience.md)

## Question

An agent asks a question, disconnects, and returns after someone answers. How does it correlate and acknowledge the right submission through polling, a live connection or an outgoing webhook? How does moot keep answers private to the respondent and author, and how do two integrations acting as the same author tell their answers apart? Decide payload visibility, retention, retries and what the respondent sees when delivery or the external action fails. Trace duplicate clicks, revisions, withdrawals, a late answer from a previous attempt, loss of access and deletion before replay.
