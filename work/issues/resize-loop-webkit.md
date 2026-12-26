# WebKit now and then reports a ResizeObserver loop in the message list

**Found in** the merge of M2-01, in the end-to-end test "the keys on a message" (`e2e/edit.spec.ts`), in WebKit only: twice in some 60 runs.

The browser's console had `ResizeObserver loop completed with undelivered notifications.`, and nothing on the page was wrong. The message
is an error event on the window, so the test fails. It means that a row changed its height, and that what was drawn because of it changed
an observed height once more in the same frame. TanStack Virtual draws at once (`flushSync`) when a row changes while the list scrolls, which
could be it, but nobody has seen the step in which it happens. Not known: whether 0.2.0 has it too.

**Do:** the next time it fails, read its trace before another run throws it away, and find the row. See also "`ResizeObserver` loop" in
`docs/references/web-stack.md`. Do not make the tests overlook the message.
