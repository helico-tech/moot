import { useEffect } from "react";
import { useLocation } from "react-router";

/** What Back closes first. Not a tooltip: nobody opened it. */
const LAYERS = ["dialog", "sheet", "menu", "popover"].map((slot) => `[data-slot=${slot}][data-open]`).join();

let at: number | undefined; // the place of the page in the browser's history, as the router counts. None: Back is not ours
let returning = false;

function onBack(event: PopStateEvent) {
  const layer = [...document.querySelectorAll(LAYERS)].at(-1), to = event.state?.idx;
  if (returning) returning = false;
  else if (layer && at !== undefined && typeof to === "number" && to !== at) {
    returning = true;
    history.go(at - to);
    layer.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  } else return;
  event.stopImmediatePropagation();
}
// Before the router has its own, which it gets when it is drawn: Chrome asks those of the window in the order in which they came.
window.addEventListener("popstate", onBack, { capture: true });

/**
 * The browser's Back closes the top layer, as Esc does, and the page below it stays. The browser has gone back by the time
 * that it says so: it is sent forward again, and the router hears of neither.
 * shortcut: only between pages of moot, a Back that leaves moot takes a dialog along; give each layer an entry in the history when somebody misses it
 */
export function useBackCloses() {
  const location = useLocation();
  useEffect(() => { at = history.state?.idx; }, [location]);
  useEffect(() => () => { at = undefined; }, []);
}
