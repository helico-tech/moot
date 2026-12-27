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

## Only on a real device

Chromium cannot show these. The first three need an iPhone, the last one an Android phone or an emulator.

- **iPhone, on its side** (R1-02). Press the message box: the page must not zoom.
- **iPhone, notifications turned off in the Settings app** (R1-06). The text says "under Notifications, moot". Check that the path is
  right in the iOS of the day.
- **iPhone, a session ended from another device** (R1-11). Open moot there: its notifications must go.
- **Android** (R1-14). README and CHANGELOG say that no real Android phone has tried moot. **Do:** when it was tried in an emulator or
  on a phone, say that instead.
