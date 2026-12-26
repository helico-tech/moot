# The page Workspace does not say its address

**Found in** the design review of M2.5-04. **Pick up with** M2.5-06, which works on the settings.

ui.md, section 5.13, wants the workspace's address as text on the settings page Workspace. It is not there, and no story of M2.5 names it.

**Do:** one line of text under the name, with the server's address in front: `chat.example.com/harbour-bikes`. It cannot be changed, so it is no
field.

**Test:** the screen `settings/workspace` shows it, also with a very long address on a phone.
