# What the review of M4 left: minor and polish

**Found in** the review of M4, [M4.md](../design-review/M4.md). **Pick up with** the next story that touches the file.

None is a blocker or a major. The ids are those of M4.md. When a problem is fixed, take its line out, and delete this file with the
last one.

## What the app does

- **The message box and other small buttons**, a phone on its side (minor; R1-02). It is 700 px wide or more, so it has the sizes of a
  desktop: the buttons in the message box are 28 px high, not 44. The text in fields is 16 px there now. **Do:** decide whether the
  sizes follow the finger (`pointer: coarse`) and not the width. That touches every control, and tablets too, so it needs its own look
  at all pictures.
- **After joining**, every size (polish; R1-19). Nothing tells a newcomer that moot can notify them, until they open the bell or the
  settings. **Do:** decide whether the start of `#general` says it once.
- **first screen's JavaScript** (minor; R1-20). 339.8 of the 340 KB are used. **Do:** the same as R1-183 in
  [M2](M2-design-polish.md): "New message" can load later, which saves about 4 KB.
- **New message and Add people, a small phone on its side** with the keyboard open, 667×375 (minor; R2-01). Only a strip of the list
  shows under the field. **Do:** in a low dialog open the list above the field, as at 844×390.
- **"Turn on notifications" in the menu of the bell** (polish; R2-02). When it works, nothing says so. **Do:** a short toast, and its
  words in ui.md section 8.
- **A device whose session was ended elsewhere** (minor; R2-03, R2-04). A push that the push service still held, up to 12 hours, can
  come after that. It stays on an open sign-in page until that is loaded again. And when moot opens at `/link` or at an invite, the
  notifications shown before stay. contract.md section 7 says that they go. **Do:** call `hidePushes()` there too and when the page
  comes into view again, or say it in the contract.

## Only on a real device

Chromium cannot show these. The first three need an iPhone, and were not part of the owner's trial of 28 December 2026. The last one
needs an Android phone or an emulator.

- **iPhone, on its side** (R1-02). Press the message box: the page must not zoom.
- **iPhone, notifications turned off in the Settings app** (R1-06). The text says "under Notifications, moot". Check that the path is
  right in the iOS of the day.
- **iPhone, a session ended from another device** (R1-11). Open moot there: its notifications must go.
- **Android** (R1-14, R2-05). README and CHANGELOG say that moot is not tried on Android yet. **Do:** when it was tried on a phone or in
  an emulator, say that instead.
