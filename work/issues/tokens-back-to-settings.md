# From Settings to the tokens of the server, and back to somewhere else

Found in the review of M5-13. Minor.

On a phone the arrow of `/account/tokens` goes to the start of the workspace. Whoever came there from Settings, Access tokens, finds the list of
channels and not the page they were on. The browser's own Back does go there. From Workspaces the arrow leads back to where one was.

It is built as [ui.md](../../docs/design/ui.md), section 5.13, says, so the design changes first.

**Maybe:** the link in Settings says where it was pressed, as the one in Workspaces does, and the arrow is then called "Back to access tokens". The
two pages are not in one part of the app: the way back loads the workspace again, as `wayBack` does now.
