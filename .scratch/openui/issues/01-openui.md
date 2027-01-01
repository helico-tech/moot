# What can moot reuse from Thesys OpenUI?

```text
Type: research
Label: wayfinder:research
Status: resolved
Assignee: Arjan van Wieringen
```

## Question

Which parts of Thesys OpenUI can run locally with moot's own React components and no provider service? Check the language, parser, catalogue, renderer, streaming, state and action boundaries against released code. Can a Rust server validate the same document without executing it? Distinguish built-in behaviour from work moot would own. Record versions, licence, dependencies and unknowns.

## Answer

OpenUI 1.4.3 can parse a growing string and render moot's React components locally without a provider. Its MIT-licensed packages expose a catalogue, not a validator for a saved document. The language includes expressions and actions, and the parser can repair input and evaluate defaults. No first-party Rust checker was found. A successful preview does not establish that the server should accept the source.

Moot would own persistence, authorisation, transport and the boundary between data and behaviour. Check install telemetry, development tools that load external scripts, bundle cost and offline behaviour before adopting a dependency. This was source research, not a runtime test.

[What moot can reuse from Thesys OpenUI — release sources and findings](https://github.com/helico-tech/moot/blob/0f83ad1c8272ab02c2709d39251da3ebfa8fa2d3/docs/references/openui-fit.md)
