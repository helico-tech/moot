# Two native browser checks change between runs

M5.9-10. Against the native binary, Chromium passed 52 of 54 cases in `files.spec.ts`, `uploads.spec.ts` and `live.spec.ts` on `c9a7107e` (the combined live and upload lane). Two failed. Both also fail on the integrated uploads branch before the live changes, `34932f2f`. No change to production UI code between these commits.

From `crates/moot-web/ui`, after building the UI and `cargo build --locked -p moot`:

```sh
./node_modules/.bin/playwright test --project=chromium --trace=off --repeat-each=5 --timeout=10000 \
  e2e/files.spec.ts:373 e2e/live.spec.ts:186
```

- **Audio.** After playing one sound and pausing another, the test cannot click the jump button. The button can disappear while Playwright waits for it to be stable. The snapshot includes message 45. The test never reaches the check that the audio kept playing.
- **Unsent messages.** Two sends fail after leaving general. The toast is correct. The expected link is `general, 2 messages not sent` but the snapshot says `general, unread, 2 messages not sent`. Find out why the read mark is missing before changing the test.

Both failed on four of five repeats each on `c9a7107e`. On `34932f2f`, audio failed five times and unsent four. With one Playwright worker on that same baseline they failed once and three times respectively in three runs. The original failures used the normal 30-second test timeout. The shorter timeout above is for reproduction only.

## Resolution

Integrated `29adc578` on `lane/M5.9-all`. The tests acted before the page caught up. Setting `scrollTop` does not mean the list has observed the scroll. Seeing a message does not mean the server has received its read mark. Wait for the scroll event and the first message in the viewport before playing audio. Wait for `channel.show` to report the read mark before sending and leaving. Neither test retries or accepts a broader label. Both passed ten consecutive runs each in native Chromium. Keep the Worker and WebKit checks in M5.9-10.
