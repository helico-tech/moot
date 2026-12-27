# Once, a test of moot at another address ended before its page had everything

**Found in** M5-10, in a whole run of `just e2e`. **Pick up with** M5.

"a command that a page shows has the address of that page" (`e2e/passkeys.spec.ts`) failed once with `route.fulfill: Fetch response has
been disposed`, at `under()` in `e2e/passkey.ts`. After that it passed 20 times in a row, and in the next whole run.

`under()` fetches each file of the page itself and hands it on. This test is done as soon as the text is there. When a file is still
on its way then, its answer goes with the browser, and handing it on is an error. The page itself was right.

**Do:** let `under()` wait for what is on its way when the test ends, or take the route away with `page.unrouteAll`.
