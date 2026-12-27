# The test of the login provider sometimes meets its own restart

**Found in** M5-20, once in a run of all tests, and not in 24 more runs of this file.

`provider.spec.ts`, "joining, signing in, and a passkey later", stops the server and starts it again with a page open. When that page says just then that somebody is there (`presence.set`), nobody answers, and the test fails with `ERR_CONNECTION_REFUSED`. Nothing is wrong in moot.

**Do:** leave the page before the server stops, or allow that one failed request, as other tests that restart do.
