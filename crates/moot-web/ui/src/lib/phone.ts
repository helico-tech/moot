import { useSyncExternalStore } from "react";

/** Whether the window fits this, and again whenever that changes. */
function watch(media: string) {
  let query: MediaQueryList | undefined;
  const now = () => (query ??= matchMedia(media)); // not before somebody asks: the unit tests have no window
  const subscribe = (changed: () => void) => {
    now().addEventListener("change", changed);
    return () => now().removeEventListener("change", changed);
  };
  return () => useSyncExternalStore(subscribe, () => now().matches);
}

/* The breakpoints of tokens.css. Only for what a class cannot say: `max-sm:h-11` is enough for looks. */

/** Whether one pane shows at a time. */
const PHONE = "(width < 43.75rem)";
export const usePhone = watch(PHONE);
/** The same, for once. */
export const onPhone = () => matchMedia(PHONE).matches;
/** Whether the right pane lies over the conversation: there is no room beside it. On a phone too. */
export const useNarrow = watch("(width < 68.75rem)");

/** Whether fingers do the pressing. A field that takes the focus by itself would open the keyboard there, over half of the page. */
export const onTouch = () => matchMedia("(pointer: coarse)").matches;
