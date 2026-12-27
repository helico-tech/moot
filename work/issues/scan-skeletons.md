# The UX scan does not see a loading line that runs off the screen

**Found in** M3-04. **Pick up with** the next story that changes `e2e/shots/scan.ts`.

On a phone the loading lines of the search results ran past the right edge of the screen. The scan said "nothing found"; somebody saw it in
the picture. Skeletons are `aria-hidden` and have no text, and the page around them cuts what sticks out, so no check looks at them.

**Do:** a check that every `[data-slot=skeleton]` lies within the screen and within the box that scrolls around it.

**Test:** `scan.spec.ts`, a bad page and a good one, as for every check.
