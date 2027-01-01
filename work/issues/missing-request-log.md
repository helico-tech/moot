# One request had no matching log line in the full test suite

**Found while planning M5.9**, on `bea7556b` with documentation changes only. Pick up with M5.9-09.

Two runs of `just ci` with default concurrency failed in `numbers::each_request_has_its_own_number` at
`crates/moot-server/tests/it/numbers.rs:215`. The test sent ten messages concurrently. It found the stored event
but got `[]` instead of one log line for a request number. This test passed with `RUST_TEST_THREADS=8` and alone:
`cargo test --locked -p moot-server --test it -- --exact numbers::each_request_has_its_own_number`.

**Fixed in M5.9-09**, `0bc1d5a5` on `lane/M5.9-all`. All four missing numbers in the reproduction were in the `http.slow` problem history. The tests share a log. The current slow threshold was 200 ms, not the one-second default. The logger counts repeated slow warnings together. Holding the writer for 1.2 seconds produced ten events, one numbered line and nine counted warnings. Flushing did not produce more numbered lines. No production loss was found.

Run the ten concurrent sends in their own test process with slow reporting off. Hold the writer across the default threshold and require one line per number, each with its own event sequence. The shared log still tests slow reporting. `just ci` passed at default concurrency, including 738 native integration and 495 web tests.

**It came back in another test**, on GitHub run 53099609542: `ops::push::sending::an_address_that_never_answers_rests` found `push.skipped` and no
`http.request`. The 200 ms came from the access test. It calls `server.set_log` with its sample, and that changed the log of the whole test process for
30 minutes. **Fixed for every test in M5.9-10:** nothing is slow in the shared log, and the sample asks for `slow` off. The ten sends run in the shared
process again, after the sample. The test that needs `http.slow` has a process of its own. With the old sample the ten sends fail. With a threshold of 1 ms the push test fails with the message from GitHub.
