# ADR 0001: The stack

Status: accepted, 24 December 2026

Changed since: [ADR 0004](0004-passkeys.md) takes out argon2 and rpassword, and adds webauthn-rs.

## Context

moot is one binary that a small team runs without help. Each library we add is code we ship, have to update and have to
trust. Before the design was finished, two test programs were built with the candidates, to see what compiles and works
together today. What they showed is in [rust-stack.md](../references/rust-stack.md) and
[web-stack.md](../references/web-stack.md).

## Decision

We accept these libraries, and no others. The reasons and the traps are in the two pages.

**Rust**, the list and the versions of [rust-stack, "Versions"](../references/rust-stack.md#versions):

- In the product: argon2, axum, base64, clap, futures-util, getrandom, hmac, http, reqwest, rmcp, rpassword, rusqlite,
  schemars, serde, serde_json, sha2, tokio, tokio-tungstenite, web-push-native.
- In tests only: tempfile, tower.

**Web**, the list and the versions of [web-stack, "Versions"](../references/web-stack.md#versions):

- In the product: @base-ui/react, @fontsource-variable/inter, @tanstack/react-query, @tanstack/react-virtual,
  class-variance-authority, cn, gemoji, react, react-dom, react-markdown, react-router, remark-gfm, tw-animate-css.
- To build and test: @axe-core/playwright, @playwright/test, @tailwindcss/vite, @types/node, @types/react,
  @types/react-dom, @vitejs/plugin-react, tailwindcss, typescript, vite, vitest.
- `openapi-typescript` 7.13.0 is run with `npx` and is not installed: it wants an older TypeScript than ours.

## What follows

- A library that is not on the list needs an ADR of its own.
- Each crate of moot lists its libraries from the first day, as in the table of rust-stack. So the lock file, CI on
  Linux and `just ci` on a Mac show early that these versions work together.
- The versions are in one place each: the workspace manifest and the one `package.json`.
- A new version of a library on the list needs no ADR. When it works differently, the reference page changes in the
  same commit.
- `reqwest` brings `aws-lc-sys`, and `rusqlite` brings SQLite. Both compile C, so building moot needs a C compiler.
- tokio-tungstenite stays on 0.29, the version that axum uses, until axum moves.
