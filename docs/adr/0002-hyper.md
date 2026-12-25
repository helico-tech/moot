# ADR 0002: hyper and hyper-util, for time limits on a request

Status: accepted, 25 December 2026

## Context

Anyone who reaches moot's address can open a connection and send half a request. `axum::serve` waits for the rest without
end, and has no setting for it. The review of 0.1.0 showed what follows: with the limit of 256 open files that a macOS service
has, 300 such connections kept everybody out until the sender left.

## Decision

`moot-server` depends on `hyper` (`http1`, `server`) and `hyper-util` (`service`, `tokio`), and has an accept loop of its own
in `http::serve` in place of `axum::serve`. axum is still the router and everything above it.

- hyper gives up on a connection that has not sent all headers of a request within 10 seconds.
- moot gives up on a body that has not come within 30 seconds. That limit is in `http.rs` and needs no library.

Both crates are in the lock file already: axum is built on them.

Not chosen:

- **A wrapper around the listener**, which closes a connection that has been silent. It cannot tell an unfinished request from an
  event stream, unless it reads HTTP itself.
- **Leaving it to a proxy.** Many teams run moot in an office network without one.

## What follows

- The loop also does what `axum::serve` did: it stops taking connections, lets open requests finish, and closes the streams.
- A connection that is kept open between two requests ends after 10 seconds too. Browsers open a new one by themselves.
- HTTP/1 only, as before. HTTP/2 to the browser is the proxy's work.
- The versions follow those that axum uses.
