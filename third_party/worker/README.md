# WebAuthn on the Worker

The source in `webauthn-rs/` and `webauthn-rs-core/`, including our changes, is under the [Mozilla Public License, version 2.0](MPL-2.0.txt). See the authors in each manifest. These copies are for the Worker only. The native program uses the unmodified crates from [upstream](https://github.com/kanidm/webauthn-rs).

Use the `src` directory, `README.md` and normalized `Cargo.toml` from each crates.io 0.6.3 archive. Their SHA-256 checksums in `Cargo.lock` are:

| Package | Archive |
|---|---|
| `webauthn-rs` | `34992d03c5424a5b84cf36911c6c7cc9a92cc2be21ae7627f0eb0b14cf86b532` |
| `webauthn-rs-core` | `3e2fc6468ea579afe16689604ef2122e7098ab69c5436e0089c024f06d0564e9` |

## Changes

- `webauthn-rs/Cargo.toml` points to the local core and enables UUID’s `js` feature. `src/interface.rs` imports two names only with the features that need them. The default attestation feature stays off, as on native.
- `webauthn-rs-core/Cargo.toml` adds the pinned `js-sys`. In `src/core.rs`, registration reads Worker time, checks the range and converts from Unix milliseconds. No other verification changes. See [ADR 0018](../../docs/adr/0018-worker-passkey-clock.md).

## Updating

First try the released crates without these changes. If registration now works on workerd, remove these copies and the target alias. Otherwise extract the two new archives outside the repository. Check their digests against the registry entries in the lockfile. Compare the three paths above in each crate with `diff -ru`. Review the upstream changes and reapply only what is needed. Compare again. Update the source fingerprints in `scripts/check-worker-source.mjs` only after review. Run `just ci`, `just test-cloudflare` and the real browser passkey tests. Do not edit the registry cache.

Before distributing the Worker, include notices and make the corresponding source of all covered packages available to recipients, including these exact changes and manifests. Do not use a link to the latest upstream branch as the source for a release.
