# New message closes when the window crosses to another layout

**Found in** M2, with R5-21. **Pick up with** the next story that touches `app/Shell.tsx`.

A dialog stays when the window crosses to another layout (docs/design/ui.md, section 5). New channel does. New message, the
palette and the shortcuts do not on the home page of a phone: a wide window has a conversation there, so `/` gives way to
`/c/1`, and the shell closes them at every new address. Turning a phone or a tablet takes away whom one had picked.

**To see it:** at 390 × 844 open `/`, press "+" beside "Direct messages", and make the window 900 × 400.

**Do:** in the shell's effect that empties `over`, pass over an address that gives way to another, as `useLeaves` in
`components/ui/layer.tsx` does. But not when the sign-in ends: they would be there again after the next one.
