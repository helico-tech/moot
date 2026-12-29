# One request had no matching log line in the full test suite

**Found while planning M5.9**, on `bea7556b` with documentation changes only. Pick up with M5.9-09.

Two runs of `just ci` with default concurrency failed in `numbers::each_request_has_its_own_number` at
`crates/moot-server/tests/it/numbers.rs:215`. The test sent ten messages concurrently. It found the stored event
but got `[]` instead of one log line for a request number. This test passed with `RUST_TEST_THREADS=8` and alone:
`cargo test --locked -p moot-server --test it -- --exact numbers::each_request_has_its_own_number`.

Check the shared test log under concurrent load. Distinguish an absent record from one the test did not observe.
No production failure established. Keep the one-line assertion and verify the full suite, not just the focused case.
