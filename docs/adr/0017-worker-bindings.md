# Build Worker bindings without a second copy of the server

For [M5.9-02](../../work/epics/M5.9-cloudflare.md#m59-02-separate-host-code-from-shared-operations), compile `moot-cloudflare` as a Wasm library that depends directly on `moot-server`. Use `wasm-bindgen` with its matching CLI and a static Wasm import in workerd. We need synchronous calls into Rust and back for SQLite. We do not need a second HTTP router or a Worker SDK in the native graph.

Use `js-sys` for the isolate clock and the `wasm_js` feature of `getrandom` for Web Crypto only on Wasm. Use `url` directly for address parsing on both hosts: the parser already used by reqwest should not require an HTTP client. Keep these versions in the workspace. See the [library notes](../references/worker.md).

The [proof](0016-worker-proof.md) is not a build step. Its copied functions, local fault controls and experimental WebAuthn clock patch must not enter the Worker package. Native builds need neither JS bindings nor a Wasm toolchain.
