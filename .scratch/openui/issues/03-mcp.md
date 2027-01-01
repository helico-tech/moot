# What can an MCP client discover and receive without a callback?

```text
Type: research
Label: wayfinder:research
Status: resolved
Assignee: Arjan van Wieringen
```

## Question

What do the released MCP specification and moot's pinned Rust SDK support for discovering a versioned component catalogue and receiving a later form answer? Compare ordinary tool calls and event polling with optional resources, notifications and elicitation. Trace a local agent disconnecting after it posts a question and returning later. Identify what is portable, capability-dependent or left to moot. Distinguish the agent from the person answering in moot.

## Answer

An ordinary MCP tool can return a versioned catalogue as data. Today, a local agent can save the event sequence before posting, disconnect, then use `event_list` to find thread replies and reread the thread after a reset. Moot supplies that history, not MCP. This does not yet support form submissions or wake a stopped agent.

Resources and live notifications are optional. MCP elicitation asks the MCP client's user, not another person in a moot channel. A later structured answer needs its own visibility, correlation and recovery rules in moot.

[MCP and a reply that comes later — protocol, SDK and moot sources](https://github.com/helico-tech/moot/blob/e3c052478233121d05198f40a2c7f33243ecda17/docs/references/mcp-message-interactions.md)
