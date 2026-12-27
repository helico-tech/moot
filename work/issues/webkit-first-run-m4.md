# The WebKit tests of 0.6.0 have never run

The owner's Mac runs Chromium only, so these have been seen by no WebKit yet: the `@webkit` tests of `profile.spec.ts` (three)
and `phone.spec.ts` (the keyboard, and the walk through the app, at two sizes). The first run on GitHub can fail for a reason that is
in the test and not in moot, such as a `visualViewport` that cannot be faked in the same way.

**Do:** Look at that run before the release of 0.6.0, and put right what it finds. The keyboard of a real iPhone is on the list of
what the owner tries.
