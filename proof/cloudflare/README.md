# M5.9-01: can the current passkey verifier run in a Worker?

**Local experiment only.** Not a deployment or a go decision for [M5.9](../../work/epics/M5.9-cloudflare.md).
The unmodified library builds but fails at registration. Changing only its source of wall time in a scratch copy
lets Chromium register and use a discoverable credential. See [ADR 0016](../../docs/adr/0016-worker-proof.md).

## Run from the repository root

Use the pinned Rust toolchain, Node 24 or newer and Chromium from Playwright 1.66.1. Install the Wasm tools if missing:

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130
```

The runner uses the npm cache for `miniflare@5.20261217.1`, `workerd@1.20261217.1` and `playwright@1.66.1`.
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
sh proof/cloudflare/run.sh           # expected four PASS lines
```

Do not run the two commands concurrently. Both build in `target/cloudflare-proof/`. The browser sees empty pages at
two localhost origins supplied by Playwright, not a local installation. Chromium's virtual authenticator starts empty.
The test passes only public WebAuthn options and answers between Chromium and a local SQLite Durable Object over test RPC.
The Worker answers every HTTP request with 404. The test removes its temporary object storage when it finishes.

## What ran

On 29 December 2026, from `8e100779` with this proof, Rust 1.100.1, Node 26.15.1 and workerd 2026-12-17:

- `cargo check --locked --target wasm32-unknown-unknown -p moot-api` passed. The same check for `moot-server`
  failed in native dependencies including `mio`, `errno`, `rustls-native-certs` and `aws-lc-sys`. The complete server
  also needs target-specific randomness features. This experiment does not link the native server.
- `prepare.mjs` takes the address, options, registration, claim and verification functions directly from
  `crates/moot-server/src/passkeys.rs` at build time. The harness supplies error reporting and one pending challenge
  per kind. This temporary source selection is not a production interface.
- The stock run reached `finishRegistration`. `webauthn-rs-core` 0.6.3 calls `SystemTime::now()` in `register_credential`
  even without attestation CAs. Rust panicked because the target has no system clock. The second build replaces this
  call with epoch milliseconds from the Worker in a private copy under `target/`. No change to Cargo's registry, the
  native build or the verification rules. The adapted Wasm alone measured 1,181,332 bytes (348,839 gzip), not the full app.
- A fresh workerd process could use the stored passkey but not the interrupted challenge. Reuse, a superseded challenge
  and an assertion from the wrong port failed. A fresh sign-in at the configured origin worked afterwards.

## Still to prove

This does **not** run the setup or session handlers, prove cookie revocation, use a physical authenticator, or run
`message.send` and `message.show` against a second object. The [storage fixture](../storage/worker/README.md) cannot
substitute for those handlers. Test the combined path locally, including rollback and replay. Resolve the clock dependency
before distribution. Hosted checks, cost measurements and a go decision still require explicit owner approval.
