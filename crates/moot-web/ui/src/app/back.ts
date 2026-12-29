import { useLayoutEffect } from "react";
import { isGuarded, leaving } from "@/lib/unsaved";

/** What Back closes first. Not a tooltip: nobody opened it. */
export const LAYERS = ["dialog", "image-viewer", "sheet", "menu", "popover"].map((slot) => `[data-slot=${slot}][data-open]`).join();

let at: number | undefined; // the place of the page in the browser's history, as the router counts. None: Back is not ours
let returning: (() => void) | undefined; // what comes once the browser is back where it was
let pressed = ""; // with what somebody pressed last: `mouse`, `touch` or `pen`. After a key, nothing

/** An Esc. Base UI shows a ring at what has the focus next when a key closed the layer: with `pointerType` it goes by that, as after a press beside it. */
function escape() {
  const how = { bubbles: true, cancelable: true };
  [...document.querySelectorAll(LAYERS)].at(-1)?.dispatchEvent(pressed ? Object.assign(new Event("keydown", how), { key: "Escape", pointerType: pressed }) : new KeyboardEvent("keydown", { key: "Escape", ...how }));
}

function onBack(event: PopStateEvent) {
  const layer = [...document.querySelectorAll(LAYERS)].at(-1), to = event.state?.idx, under = to === at && !event.state?.step;
  if (returning) {
    const then = returning;
    returning = undefined;
    then();
  } else if (at === undefined || typeof to !== "number") return;
  else if (layer && (to !== at || under)) {
    returning = escape; // and not now: whoever sees that it has closed can go back again
    history.go(at - to || 1);
  } else if (under) history.back(); // the step of a layer that has closed since: nobody sees it, so it takes no Back of its own
  else if (to !== at && isGuarded()) {
    const by = to - at;
    returning = () => leaving(() => history.go(by));
    history.go(-by);
  } else return;
  event.stopImmediatePropagation();
}
// Before the router has its own, which it gets when it is drawn: Chrome asks those of the window in the order in which they came.
window.addEventListener("popstate", onBack, { capture: true });
window.addEventListener("pointerdown", (event) => { pressed = event.pointerType; }, { capture: true });
window.addEventListener("keydown", (event) => { if (event.isTrusted) pressed = ""; }, { capture: true });

/**
 * The browser's Back closes the top layer, as Esc does, and the page below it stays. The browser has gone back by the time
 * that it says so: it is sent forward again, and the router hears of neither. Below the first page of a visit there is nothing
 * of moot: there each layer that opens sees to it that Back has a `step` to take away (layer.tsx). With something on the page
 * that is not saved it is sent forward the same way, and asks.
 */
export function useBackCloses() {
  useLayoutEffect(() => {
    at = history.state?.idx;
    return () => { at = undefined; };
  }, []);
}

/** Another Back can arrive before the router draws the page that a tap or Forward just opened. */
export function acceptedPosition(index: number) {
  if (at !== undefined) at = index;
}
