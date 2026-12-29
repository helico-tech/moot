# Isolate the browser passkey experiment from the native build

For [M5.9-01](../../work/epics/M5.9-cloudflare.md#m59-01-prove-current-rust-handlers-on-cloudflare) only, build a
throwaway Wasm crate under `target/`. Use `wasm-bindgen` with its matching CLI to call Rust from workerd, the `js`
feature of `uuid` and `wasm_js` of `getrandom` for Worker randomness. Use the versions already selected in the workspace
lockfile. Run the existing Miniflare and Chromium tools locally. None of these become native dependencies.

`webauthn-rs-core` 0.6.3 reads `std::time::SystemTime::now()` during registration. Compare the stock build with a
scratch copy that gets wall time from `js-sys` instead. Do not change the verifier, credentials or origin checks, edit
the Cargo cache, or ship this experimental build. A production solution requires a reviewed upstream fix or maintained
clock adapter and a licensing check before distribution.
