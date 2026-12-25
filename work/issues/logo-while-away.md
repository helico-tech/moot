# The logo is missing while the server is away

**Found in** M1-09, on a picture of the phone's home page with the server stopped.

`/favicon.svg` has no hash in its name, so the browser asks the server about it each time (`no-cache`). Who opens a channel on a phone, and
goes back to the list while the server is away, sees the browser's sign for a broken picture beside the workspace's name. The same when a
desktop window becomes narrow. It is good again after a reload.

**Do:** the logo in the sidebar and on the sign-in card (`features/sidebar/Sidebar.tsx`, `features/auth/Card.tsx`) comes from a file in
`src/`, imported, so that it has a hash and stays in the browser's cache. The icon of the browser's tab stays where it is.

**Test:** end to end on a phone: open a channel by its address, stop the server, go back; the picture has a `naturalWidth` above 0.
