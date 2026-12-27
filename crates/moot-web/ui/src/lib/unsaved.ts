/* What is on a page and not saved: ui.md, section 8, "Leaving with changes". One page at a time has any. */

type Ask = (leave: () => void) => void;
let ask: Ask | undefined, before: Ask | undefined; // `before`: what asked until `letGo`

/** The browser asks by itself before it loads another page or closes the tab. */
const warn = (event: BeforeUnloadEvent) => event.preventDefault();

/** From here on `asks` is called before anybody leaves, with what leaves. Until what it returns is called. */
export function guard(asks: Ask) {
  ask = asks;
  window.addEventListener("beforeunload", warn);
  return () => {
    if (ask === asks) letGo();
    if (before === asks) before = undefined;
  };
}

/** Nothing on this page is worth a question any more: somebody chose to leave, or the page is that of nobody. */
export function letGo() {
  before = ask;
  ask = undefined;
  window.removeEventListener("beforeunload", warn);
}

/** They are still here, because what should have taken them away failed: it asks again. */
export function stay() { if (before) guard(before); }

export const isGuarded = () => ask !== undefined;

/** Leaves the page: at once, or after a yes. */
export const leaving = (leave: () => void) => (ask ? ask(leave) : leave());
