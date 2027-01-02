# Chromium once did not keep a page for Back

`restored.spec.ts`, "Back to a page that the browser had kept loads it again", failed once in the repeated run on the Worker: Chromium loaded the page anew. The test needs the
kept one; for a person both are good. It passed 200 times in the Linux container, half of them on an overloaded machine.

On recurrence, read the reasons that the browser gives (`notRestoredReasons`): they are in the report now.
