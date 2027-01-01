# Browser failures on the Worker on Linux

GitHub runs [53118787243](https://github.com/helico-tech/moot/actions/runs/53118787243), [53122557799](https://github.com/helico-tech/moot/actions/runs/53122557799) and [53124649908](https://github.com/helico-tech/moot/actions/runs/53124649908) failed in different browser cases on the Worker. The native browser job passed.

Use `just webkit-cloudflare --repeat-each=10 --grep 'case name'` to reproduce on a Mac. Safari runs only inside Docker. The container uses its own Linux `miniflare` and `workerd` in `target/check-worker-linux`, not the Mac tools in `target/check-worker`. As with `just e2e-cloudflare`, install the pinned `wasm-bindgen-cli` in `target/tools` first. The runner does not enable traces, video or screenshots.

| Case | What arrived, and what changed |
|---|---|
| `shell.spec.ts:141`, a part that does not load | WebKit counted 3 instead of 2. A late notification from `/kit/lists` arrived after counting started; the two new documents were chat and the settings reload. The test now counts actual new documents. |
| `shell.spec.ts:519`, the network goes away | WebKit counted 2 instead of 1, again with a late notification from `/kit/lists`. The test still checks that only the chat document loads. |
| `live.spec.ts:755`, reconnect after a restart | WebKit counted 1 instead of 0; the notification was from the initial `/test` document, not a reload. Counting new documents gives 0. |
| `shell.spec.ts:744`, Back closes a dialog | Back went from `/c/9` to `/c/3` while the lazy dialog had not opened. The test now waits for the name field to have focus and checks that typing reached it before going Back. |
| `passkey.ts:64`, numeric HTTPS addresses | A lazy asset request from the test's route was cut off with `apiRequestContext.fetch: Test ended`. The test leaves the page and waits for route handlers before teardown. Linux passed ten repeats; the Mac had one remaining browser error at `fixtures.ts:95`, not at the fetch. |
| `passkey.ts:64`, the command uses the page's address | The same teardown race and fix. Unrouting while the app was still there let idle imports go to the blocked proxy, so the test leaves the page first. |
| `restored.spec.ts:62`, background on Back | On Linux, a capture could hang without returning even one frame when started during the history traversal. The test waits for Chromium to report that it restored the cached document, then compares the same image, with the server paused and the same assertion deadline. The server always resumes. |
| `keyboard.spec.ts:348`, Page Down and Space move focus | **Open.** WebKit moved focus from message 69 to 40 instead of a later one. Older rows arrived between two 530 px scrolls, roughly doubling the list height. The trace points to a scroll offset losing its anchor during a prepend; no fix has been verified. |
| `profile.spec.ts:61`, changed profile picture | **Open.** The picture check did not fail in local repeats. The GitHub report does not include the received dimensions, colour or decode error. No change. |
| `live.spec.ts:781`, a very old tab | **Open.** Linux Chromium received `message.created` instead of `reset`. Waiting for a browser socket to close did not work; pausing the Worker relay still allowed one failure in ten. Check whether the reconnect beats the Workspace retention alarm after the test clock jumps. Native runs cleanup at startup with the test clock; the Worker prunes through the alarm. The reset assertion is unchanged. |

The last focused WebKit run passed all 60 cases. Linux Chromium passed 34 of 40: ten each for both passkey cases and the restored background, and four for the old tab. Mac Chromium passed 37 of 40; the numeric-address and old-tab failures were in the browser error checks. No product behaviour or assertion thresholds changed. Do not mark the Worker browser gate stable until these remaining failures are understood.
