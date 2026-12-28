# M4 Notifications (0.6.0)

**Goal.** moot reaches people who are not looking at it, shows who is around, and feels at home on a phone.

**At the end a person can** put moot on their Home Screen, get a push for what is for them, see who is active and who is typing, and set
their own name, picture, status and level.

"contract 6" means section 6 of [contract.md](../../docs/design/contract.md); the same for
[testing](../../docs/design/testing.md), [ui](../../docs/design/ui.md) and [release](../../docs/design/release.md).
Every story also meets "Done means" in [AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M4-01 | Your profile | yes |
| M4-02 | Presence and typing | yes |
| M4-03 | Web Push on the server | |
| M4-04 | Notifications on this device | yes |
| M4-05 | An app on the phone | yes |
| M4-06 | Release 0.6.0 | |

## M4-01 Your profile

**Goal.** People look like themselves: a name, a picture and a line about what they are doing, in each workspace. The handle is in
the account since M2.5-06. The profile is here and not in M5,
because the notifications page of M4-04 needs `user.update` too.

**Depends on:** M3-05

**Done when**

- [x] The story starts with `node scripts/progress.mjs milestone M4 doing`.
- [x] `user.update` does what contract 4 says, for yourself and, by an admin, for a bot. It writes `user.updated`, and `notify.updated` when
      `notify` changed. A person's new name is also where they start in the next workspace. Their handle is refused here.
- [x] A picture is a loose upload of the caller, of the four types and at most 2 MB. Every member can read it, it is not swept, and the
      old one is removed.
- [x] `/settings/profile` is that of ui 5.13. The browser crops to a square of at most 512 px before it uploads. Leaving with changes asks.
- [x] A change shows at once for others, on old messages too, and in this workspace only. The page says so to who is in more than
      one.
- [x] `/settings` is the list on a phone and Profile when wider. The theme moves to the Profile page. Your menu has "Set a status", and your
      own profile has "Edit profile".
- [x] In the demo Mia, Tom, Priya and Jonas have a drawn picture.

**Test**

- Operations: `user.update`
- Rust: every string of testing 9.2 as a status.
- `files.rs`: someone else's upload as a picture, a wrong type, too big, a picture that a day has passed over.
- End to end: E5-01
- Screens: `settings/profile`, `settings/profile-saved`

## M4-02 Presence and typing

**Goal.** See who is there and who is about to answer.

**Depends on:** M4-01

**Done when**

- [x] `presence.set` and `typing.start` do what contract 4 says. Neither is stored. Bots have no presence.
- [x] Presence follows contract 6: active for 10 minutes, `away` at once, 10 seconds after the last stream closes. `client.boot` fills
      `active_user_ids`, and each new stream gets `presence` just before its first `ping`.
- [x] The app says `active` and `away` as contract 6 describes, and again after every connection.
- [x] Dots show beside people as in ui 4 (`avatar`), in the sidebar, the header, the people pane and the profile. The people pane lists the active
      first.
- [x] Who is typing shows in the line under the composer, and on a phone over the bottom of the list. It moves nothing, ends 5 seconds after the
      last sign, and at once when the message arrives. Threads send none.
- [x] The demo's presence is that of testing 5, with no socket open.

**Test**

- Operations: `presence.set`, `typing.start`
- `events.rs`: the `presence` frame in the order of contract 5; `typing` goes to the members but not to the typist.
- Vitest: `applyEvent` for `presence` and `typing`, each also twice.
- End to end: E2-05, E2-06
- Screens: `conversation/typing`

## M4-03 Web Push on the server

**Goal.** A message for someone who is away reaches their device, encrypted, through the browser maker's push service, and nobody else's.

**Depends on:** M4-02

**Done when**

- [x] `workspace/0003_push.sql` has `push_subscriptions` and `workspace.push_key` of contract 2. The key is made at the next
      start.
- [x] `push.key`, `push.subscribe` and `push.unsubscribe` do what contract 4 says. `push.subscribe` takes only the four push services,
      and needs a session.
- [x] After the commit of `message.send`, a push goes to everyone whom the rule of M2-07 names, unless one of their clients said `active` in the
      last 2 minutes.
- [x] Title, body, tag, address, lifetime and urgency are those of contract 6 ("Who is notified"). 404 or 410 removes the
      subscription; any other failure is one line in the log.
- [x] Sending never slows `message.send` down.
- [x] A session that ends, by signing out, from another device or with its passkey, ends its pushes in every workspace. Before it sends, the server looks whether the session still
      exists. Two workspaces of one person have a subscription each; the title names the workspace. The demo never sends one.

**Test**

- Operations: `push.key`, `push.subscribe`, `push.unsubscribe`
- `ops/push.rs`: a subscription for a local receiver, written into the store; the body is decrypted with the test's own key and the
  signature checked (testing 4.4, the last paragraph).
- Rust: an endpoint at another host, or on plain HTTP, is refused; at 21 subscriptions the oldest goes.

## M4-04 Notifications on this device

**Goal.** One switch turns pushes on. When it cannot work, the page says why and what to do.

**Depends on:** M4-03

**Done when**

- [x] `public/sw.js` and `app/push.ts` are those of web-stack ("Installable app and push"): push only, no cache. The page
      registers the worker with the scope of its workspace, so each has a switch of its own. The worker shows every push it
      gets.
- [x] Pressing a notification brings moot to the front at that message, or opens it.
- [x] `/settings/notifications` is that of ui 5.13, with each state: off, on, blocked by the browser, not yet
      on the Home Screen of an iPhone.
- [x] "Notify me about" sets your own level with `user.update`. A channel with a level of its own keeps it.
- [x] The menu of the bell says "Notify me about" again, without the hint that there are no notifications yet (`NotifyMenu.tsx`). Choosing "Every
      message" or "Mentions" there while pushes are off asks for the permission, or says why it cannot (M2 review, R3-108).

**Test**

- End to end: E5-07, E5-08
- Screens: `settings/notifications`, `settings/notifications-on`, `settings/notifications-blocked`

## M4-05 An app on the phone

**Goal.** moot on a phone feels made for it. Every screen built so far has been small-screen from its first day; this story finishes what only
shows on a real phone.

**Depends on:** M4-04

**Done when**

- [x] `manifest.webmanifest` and the icons of ui 9 are served (`icon-192.png`, `icon-512.png`, `icon-maskable-512.png`, `badge-96.png`). Chrome
      says that the page can be installed. The app is the server and not one workspace: it starts at `/`, its scope is `/`, and
      switching stays inside it (ui 9).
- [x] Every line of ui 3 ("Phone, below 700 px") holds on every screen of the catalogue up to M4.
- [x] With the keyboard open the composer sits on it and the newest message is in view, on iOS too (`visualViewport`).
- [x] Nothing is under the notch or the home bar, also when moot runs from the Home Screen.
- [x] Pages slide in and out as ui 2 ("Motion") says; with reduced motion they only fade.
- [x] Items 26 to 29 of the quality bar (ui 11) hold for every row, and `just shots` says "nothing found" for every row.
- [x] Every row up to M4 is in `screens.ts`, and `MILESTONE` is `M4`.

**Test**

- End to end: E5-09. E1-16, E2-09 and E3-09 again.
- `just shots`, whole.
- With Playwright's WebKit at 390×844 and 320×568: open, write, thread, picture, search, settings.

## M4-06 Release 0.6.0

**Goal.** Version 0.6.0 is out and runs on the owner's Mac, and has been in the owner's hand on a phone.

**Depends on:** M4-01 to M4-05

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M4 are `pass`, and `work/design-review/M4.md` is written.
- [x] The owner tried it before the release, on an address with HTTPS: an iPhone with moot on the Home Screen, the keyboard, a real push
      for each of two workspaces, pressing it, and signing in with a passkey in the app on the Home Screen. No machine can check this
      (testing, "Not in v1"). Done on 28 December 2026: each step was right ([M4.md](../design-review/M4.md#on-a-real-iphone)).
- [ ] The same on Android. Not tried on Android yet: there is no phone and no emulator here. The release does not wait for it.
- [x] README and CHANGELOG say what works now, and that it is not tried on Android yet.
- [ ] `just release 0.6.0` ends without an error (release 6): tag, GitHub release, image, formula.
- [ ] On the owner's Mac: upgraded with Homebrew, `moot --version` prints `moot 0.6.0`, the service runs.
- [ ] `work/progress.json` has M4 as `released`, `v0.6.0`, in Homebrew.

**Test**

- The smoke check of release 6, step 12.
