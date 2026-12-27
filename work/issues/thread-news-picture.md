# The picture of new replies in a thread is not the same in every run

**Found in** the join of 0.4.0 with main. In 2 of 5 runs of `just shots` on a phone, the arrow back in `conversation/thread-news` said 2 and not 1.

`threadNews` in `e2e/shots/screens.ts` opens `#website` and leaves it at once. When it leaves before the newest message was on the screen, `#website` is
not read, and its mention still counts. moot is right both times; only the picture is not steady.

**Do:** let `threadNews` wait until `#website` is read before it goes back.
