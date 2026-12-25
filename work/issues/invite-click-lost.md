# A click on Invite people can do nothing

Found by CI on `9d959f4` (M1-06), run 51785389142. Not seen on a Mac.

"Invite people stands in four places, and each has the focus again" (`e2e/invites.spec.ts`) failed
on Linux at its first place, the sidebar: the click went through, and the dialog did not come in
5 seconds. The other 182 tests passed.

Find out which it is before changing anything: the click fell on something that was replaced while
the page still loaded, which a person on a slow machine meets too, or only the test is too early.
In the first case fix the app. Do not raise the timeout and do not add a retry.

Done when the cause is written in the commit message and the test passes 20 times in a row with the
processor slowed down.
