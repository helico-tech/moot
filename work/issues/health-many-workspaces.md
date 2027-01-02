# With more than ten open workspaces the full health check on Cloudflare always fails

`GET /healthz/full` asks each open workspace, and answers `503 not well` at once when there are more than ten (`crates/moot-cloudflare/src/server/check.rs`).
moot itself works. The limit keeps one public request from waking everything, but no page for who runs a server says so, and a monitor warns for ever.

To do: check ten at a time in turn, or only the server above ten, and say in the docs what the answer covers. Look at it together with
[the 503 without a reason](health-503-once.md).
