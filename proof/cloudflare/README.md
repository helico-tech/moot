# M5.9-01: current Rust handlers on Cloudflare

**Local and [hosted checks](hosted.md) passed with a clock change. The owner approved proceeding on Workers Paid.**
Chromium registered a passkey, signed out and signed back in. The Rust message and event handlers used a second
SQLite Durable Object. Stock `webauthn-rs-core` still fails at registration. This is a throwaway experiment,
not a deployment package.
See [ADR 0016](../../docs/adr/0016-worker-proof.md) and the [gate](../../work/epics/M5.9-cloudflare.md#m59-01-prove-current-rust-handlers-on-cloudflare).

## Run locally from the repository root

Use the pinned Rust toolchain, Node 24 or newer and Chromium from Playwright 1.66.1. Install the Wasm tools if missing:

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130
```

On a cold machine with package downloads allowed, prime the caches first:

```sh
node proof/cloudflare/prepare.mjs
(cd target/cloudflare-proof && cargo fetch --target wasm32-unknown-unknown &&
  npm install --prefix . --ignore-scripts --no-save --no-package-lock --no-audit --no-fund \
    miniflare@5.20261217.1 workerd@1.20261217.1 playwright@1.66.1 &&
  ./node_modules/.bin/playwright install chromium)
```

```sh
sh proof/cloudflare/run.sh --stock   # expected nonzero: Wasm target has no system clock
sh proof/cloudflare/run.sh           # expected eight PASS lines
(cd target/cloudflare-proof && cargo clippy --offline --target wasm32-unknown-unknown -- -D warnings)
rustfmt --edition 2024 --check --config skip_children=true proof/cloudflare/{lib,store}.rs
```

Since M5.9-05 the default run uses the [Worker clock adaptation](../../docs/adr/0018-worker-passkey-clock.md) instead of making another private copy. `--stock` still selects the unmodified registry verifier for this experiment. Run these in order, not concurrently. Both builds use `target/cloudflare-proof/`. Playwright intercepts all requests
to `https://moot.test` and a second port. It passes JSON and cookie headers to local test RPCs. No external traffic,
real TLS endpoint or Cloudflare credentials. The local entry point `local.mjs` returns 404 over HTTP. The test removes
its temporary object storage after three workerd processes have used it. No hosted resources to remove.

## What ran locally

On 29 December 2026 at `1baf0719`, Rust 1.100.1, Node 26.15.1, wasm-bindgen 0.2.130 and the pinned tools above:

- `prepare.mjs` and `sources.mjs` build a slice of the server. Since M5.9-02 the proof links `moot-server` directly for
  the clock, secrets, operation lookup, input checks, text and mentions. It still selects functions for the rest of
  the experiment. The [workspace build](../../docs/references/worker.md) never reads these proof files.
- Stock `webauthn-rs-core` 0.6.3 calls `SystemTime::now()` during registration even without attestation CAs.
  The Wasm target has no system clock. In a private copy under `target/`, the second build replaces that call with
  Worker epoch milliseconds. No changes to the verifier, Cargo cache, workspace dependencies or native builds.
- Both objects used all numbered SQLite migrations. Setup checked a one-use link. Chromium's virtual authenticator
  created a discoverable credential. The Rust setup path ran through account creation and the first session. Instead
  of opening native storage it handed the new owner's UID to a separate object to seed one workspace and three channels.
  This does not test the server directory, cross-object repair or the deployment setup key.
- The browser used moot's own secure, HTTP-only session cookie. A saved copy worked before logout and failed after it,
  also after restart. A pending challenge did not survive restart. Mismatched and consumed challenges failed. The
  request guard and the verifier independently rejected a wrong port. Fresh sign-in worked with the stored passkey.
- For each workspace call, Server checked the cookie against its session table. Workspace looked up the active user
  by UID. No session secret crossed that boundary. Leaving a private channel hid both its message and the stored
  event. Deactivation denied reads even with a valid server session.
- `store.rs` passes numbered SQL and bound values to workerd, drains positional rows and uses SQLite `changes()`.
  It supports only the types used here and rejects integers outside JavaScript's safe range. A local call must
  finish synchronously. An error throws inside `transactionSync`. No cross-object call runs in that transaction.
- A missing attachment failed after inserting a message. A separate fault checked the message and its event were
  both present, then threw. Neither left a row or advanced the cursor. A successful `message.send` and a nonce
  retry produced one message and event. After another restart `message.show` returned the same message and
  `event.list` returned its event once from the preceding nonzero cursor. The next page was empty without a reset.

This does not exercise the native HTTP router, full operation dispatch, live delivery, push, logs, DMs or cancellation.
The [storage fixture](../storage/worker/README.md) separately covers repair and R2, not those application paths.

## Local measurements and limits

The adapted Wasm was 1,482,727 bytes (447,386 gzip). With the JavaScript modules, 1,499,694 bytes uncompressed at
`1baf0719`, or 1,499,977 after moving fault controls to `local.mjs` and running the eight checks again.
This excludes the migration text bindings, UI and the rest of the app. A successful workspace call used one Server
and one Workspace invocation. Local RPC counts are not billed usage or a measure of hosted startup or CPU time.

For comparison, two `just speed` runs on the unchanged native implementation measured 5.1 and 5.3 ms p95 for
`message.send` (300 sends), 30.3 and 30.5 ms to `/healthz` on the large fixture (slowest of five), and a 13 MB
release binary. All server budgets passed. Both runs failed the separate sender browser budget: 77.7 and 100 ms
p95 against 50 ms. These are native numbers, not a comparison of equivalent hosted workloads.

Public limits checked on 29 December 2026, not account entitlements:

- [Workers](https://developers.cloudflare.com/workers/platform/limits/): 64 MiB uncompressed, 1 second startup,
  128 MB per isolate. HTTP CPU per request: 10 ms Free, 30 seconds by default on Paid. Free has 100,000 requests/day.
- [SQLite Durable Objects](https://developers.cloudflare.com/durable-objects/platform/limits/): 1 GB per object on Free,
  10 GB on Paid. SQL statements up to 100 KB with 100 bound parameters. Check object CPU separately from HTTP CPU.
  [Free daily allowances](https://developers.cloudflare.com/durable-objects/platform/pricing/) include 100,000 object
  requests, 13,000 GB-s, 5 million rows read and 100,000 rows written.

Before distribution, get a supported clock source or review a maintained adaptation. The existing
[passkey libraries](../../docs/references/passkeys.md#the-library) use MPL-2.0. If shipping a changed library, check
how to supply its modified source and notices, not just a link to the unchanged release.

Do not deploy `local.mjs`. The [hosted run](hosted.md) used a separate, gated entry point without local fault controls.
Any repeat needs fresh owner authorization under the [hosted checks](../../docs/design/testing.md#cloudflare-checks).
