# Seven browser cases failed on the Worker on GitHub

GitHub run 53118787243 on `dc098cfd`, 1 January 2027, job `e2e-cloudflare`. Chromium: 494 passed, 3 failed, 6 skipped. WebKit: 116 passed, 4 failed. The native browser job passed. All session and access cases that failed in run 53099609542 passed.

| Browser | Case | Where |
|---|---|---|
| WebKit | with the network gone the app stays (also failed in the first run) | `shell.spec.ts:519`, number of page loads while offline |
| WebKit | a part of the app that does not load says so | `shell.spec.ts:141`, number of page loads |
| WebKit | E1-13 reconnect after a restart | `live.spec.ts:755`, number of page loads |
| WebKit | Back closes what is open over the page first | `shell.spec.ts:744`, the address after Back |
| Chromium | E7-10 an address of numbers has no passkeys | `passkey.ts:64`, the test's own request to the server |
| Chromium | a command that a page shows has the address of that page | the same line |
| Chromium | while it loads again, a page shows its background | `restored.spec.ts:62`, see [the earlier issue](restored-background.md) |

Six of the seven passed in the first run, which had the same web app apart from tests. The cause is not known. Three WebKit cases count page loads. Find out first whether the page really loads once more than it should, which would be a fault in moot, or whether the test counts wrongly. The report keeps no message or trace: print the received value with each failure.

WebKit must not run on the Mac of the owner. Use GitHub, with only these cases if possible.
