# Worker bindings

Checked 29 December 2026 for [ADR 0017](../adr/0017-worker-bindings.md). The versions are in `Cargo.toml` and `Cargo.lock`.

- [wasm-bindgen](https://wasm-bindgen.github.io/wasm-bindgen/reference/deployment.html) 0.2.130 and the CLI of that exact version. Build `wasm32-unknown-unknown`, generate `--target web`, import the compiled module and call `initSync({ module })` once per isolate. Use [Result](https://wasm-bindgen.github.io/wasm-bindgen/reference/types/result.html) for errors. A failed write must reach the transaction owner as a failure, not a successful return containing an error.
- [js-sys Date](https://docs.rs/js-sys/0.3.107/js_sys/struct.Date.html#method.now) 0.3.107 supplies Unix milliseconds. Read it in a request. [Workers time](https://developers.cloudflare.com/workers/runtime-apis/performance/) may not advance during CPU work. Never spin waiting for a later reading. This does not fix a library's own calls to `SystemTime::now()`.
- [getrandom](https://docs.rs/getrandom/0.4.4/getrandom/#webassembly-support) 0.4.4 uses [Web Crypto](https://developers.cloudflare.com/workers/runtime-apis/web-crypto/) with `wasm_js`. No global Rust flags. On [failure](https://docs.rs/getrandom/0.4.4/getrandom/fn.fill.html) discard the entire buffer, issue nothing and return a generic internal error.
- [url](https://docs.rs/url/2.5.9/url/struct.Url.html) 2.5.9 parses an address. It does not check whether a connection to that address is safe. Keep the outgoing destination and redirect checks on the host that connects.

## Local check

Install `wasm32-unknown-unknown` for the pinned Rust toolchain. Run `cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130`, then `just test-cloudflare`. The script checks the two dependency trees, runs Wasm Clippy, builds the workspace crate and checks its bindings against `docs/openapi.json` in [Miniflare](https://developers.cloudflare.com/workers/testing/miniflare/) 5.20261217.1 with workerd 1.20261217.1. No browser, account or Wrangler. With packages already cached, set `CARGO_NET_OFFLINE=true` and `npm_config_offline=true`.

The [browser proof](../../proof/cloudflare/README.md) is a separate experiment. It does not establish that the full dispatcher or the WebAuthn verifier builds for production.
