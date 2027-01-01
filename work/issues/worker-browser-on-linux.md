# Browser failures on the Worker on Linux

GitHub runs [53118787243](https://github.com/helico-tech/moot/actions/runs/53118787243), [53122557799](https://github.com/helico-tech/moot/actions/runs/53122557799) and [53124649908](https://github.com/helico-tech/moot/actions/runs/53124649908) failed in different browser cases on the Worker. The native browser job passed.

Use `just webkit-cloudflare --repeat-each=10 --grep 'case name'` to reproduce on a Mac. Safari runs only inside Docker. The container uses its own Linux `miniflare` and `workerd` in `target/check-worker-linux`, not the Mac tools in `target/check-worker`. As with `just e2e-cloudflare`, install the pinned `wasm-bindgen-cli` in `target/tools` first. The runner does not enable traces, video or screenshots.

| Case | What arrived, and what changed |
|---|---|
| `shell.spec.ts:141`, a part that does not load | WebKit counted 3 instead of 2. A late notification from `/kit/lists` arrived after counting started; the two new documents were chat and the settings reload. The test now counts actual new documents. |
| `shell.spec.ts:519`, the network goes away | WebKit counted 2 instead of 1, again with a late notification from `/kit/lists`. The test still checks that only the chat document loads. |
| `live.spec.ts:755`, reconnect after a restart | WebKit counted 1 instead of 0; the notification was from the initial `/test` document, not a reload. Counting new documents gives 0. |
| `shell.spec.ts:744`, Back closes a dialog | Back went from `/c/9` to `/c/3` while the lazy dialog had not opened. The test now waits for the name field to have focus and checks that typing reached it before going Back. |
| `passkeys.spec.ts`, E7-10 numeric HTTPS addresses | A lazy asset request from the test's route was cut off with `apiRequestContext.fetch: Test ended`. The test leaves the page and waits for route handlers before teardown. The separate browser error at `fixtures.ts:95` did not recur in 30 Mac Chromium runs, so the request is still unknown. |
| `passkey.ts:64`, the command uses the page's address | The same teardown race and fix. Unrouting while the app was still there let idle imports go to the blocked proxy, so the test leaves the page first. |
| `restored.spec.ts:62`, background on Back | On Linux, a capture could hang without returning even one frame when started during the history traversal. The test waits for Chromium to report that it restored the cached document, then compares the same image, with the server paused and the same assertion deadline. The server always resumes. |
| `keyboard.spec.ts:348`, Page Down and Space move focus | WebKit moved focus from message 69 to 40. With the older page held back in the test, the browser had scrolled 530 px but the list still knew 0. Adding 50 rows then changed the first visible message from 472 to 419 in the native demo. The list now waits for the scroll to settle before showing older rows, even if it already asked for them. The test checks the visible message and its position as well as focus. |
| `profile.spec.ts:61`, changed profile picture | **Open.** The picture check did not fail in local repeats. The GitHub report does not include the received dimensions, colour or decode error. No change. |
| `live.spec.ts`, E1-14 a very old tab | In three of five Linux Chromium runs, `Listen` beat the Workspace alarm after the 31-day jump. The three events were still stored, so [the stream](../../docs/design/contract.md#the-stream) correctly replayed them. It sends `reset` when the cursor is out of range. Like native, the Worker test clock now waits for cleanup at startup, before accepting connections. Both hosts have socket checks before and after cleanup. The browser still checks that `reset` comes first. |

Before the clock fix, the focused WebKit run passed all 60 cases. Linux Chromium passed 34 of 40: ten each for both passkey cases and the restored background, and four for the old tab. Mac Chromium passed 37 of 40; the numeric-address and old-tab failures were in the browser error checks.

With the clock fix, Chromium on Linux and on the Mac passed 20 runs each of the old tab and the numeric address. No product behaviour or assertion thresholds changed. The other open cases still need investigation.
