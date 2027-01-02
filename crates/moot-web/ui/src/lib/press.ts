/**
 * A press on the arrow back of a page that gives way to another one meanwhile, as a frame does to the page it stood for. The new page has
 * an arrow in the same place, and the press ends there. Browsers want both halves on one element, and would lose it.
 */
let began: Element | null = null, done = false;
if (typeof window !== "undefined") {
  window.addEventListener("pointerdown", ({ target }) => {
    began = target instanceof Element ? target.closest("[data-slot=page-header] > [data-slot=icon-button]") : null;
    done = false;
  }, true);
  // A browser that does make a click of a finger would do the same a second time. A key has no `detail`.
  window.addEventListener("click", (event) => {
    if (done && event.detail) event.stopPropagation();
    done = false;
  }, true);
}

/** For `onPointerUp` of an arrow: whether this was the end of a press on the one that stood here before. */
export function endsHere({ button, currentTarget }: { button: number; currentTarget: Element }) {
  done = button === 0 && began !== null && began !== currentTarget && !began.isConnected;
  began = null;
  return done;
}
