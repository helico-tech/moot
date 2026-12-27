# A page from before an upgrade can meet answers that it cannot read

**Found in** the review of M5-19. **Pick up with** the next change that takes away or renames something in an answer.

A page that is open during an upgrade is still the old app. When the events start over it gets a `reset`, asks `client.boot`
again, and draws the answer. After M5-19 the names in it are others, so a page from before 0.7.0 says "Something broke here" beside
"moot was updated. Reload". That page cannot be changed any more; the changelog says what to do.

From 0.7.0 on names stay ([contract.md](../../docs/design/contract.md#names)), so this comes back only when that rule is broken.

**Do:** in `read()` in `ui/src/app/boot.ts`, when `boot.version` is another one than `version`, do not draw the answer. Loading the
page again at once is the short way, but it takes away what is typed in an open dialog and the files that wait in the composer. A
page that has any of these has to wait for the person to press Reload. A tab that slept for a month gets a `reset` too, and today
goes on without a reload.
