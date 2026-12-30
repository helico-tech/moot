# Keep the registration clock change on the Worker only

[The proof](0016-worker-proof.md) found that `webauthn-rs-core` 0.6.3 calls a missing system clock even when we ask for no attestation. Until upstream supplies a supported clock, use a [local copy](../../third_party/worker/README.md) of that version on the Worker only. Read Unix milliseconds from the same `js-sys` clock as the Worker and reject an invalid time. Do not change credential verification, attestation policy or origin checks.

The `webauthn-rs` facade pins its core exactly. Point the facade’s manifest at the local core and enable `js` on its existing `uuid` dependency (including its internal random source). Gate two imports with the features that use them: Cargo does not cap lint levels for local paths and the facade denies unused imports with default features off. Exclude both packages from workspace membership. A workspace-wide Cargo patch would also change native builds. A generated dependency in `target` would break ordinary locked commands in a fresh checkout.

Check the source changes against the locked archives. Keep the upstream notices and the MPL-2.0 text. Distribution requires independent review and access to the exact covered source, including the changes, in both Worker release formats. Remove the copies once the released upstream library works in workerd and passes the same browser checks.
