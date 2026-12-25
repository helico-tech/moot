import { useSyncExternalStore } from "react";

/** Whether the window fits this, and again whenever that changes. */
function watch(media: string) {
  const query = matchMedia(media);
  const subscribe = (changed: () => void) => {
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  };
  return () => useSyncExternalStore(subscribe, () => query.matches);
}

/* The breakpoints of tokens.css. Only for what a class cannot say: `max-sm:h-11` is enough for looks. */

/** Whether one pane shows at a time. */
export const usePhone = watch("(width < 43.75rem)");
/** Whether the right pane lies over the conversation: there is no room beside it. On a phone too. */
export const useNarrow = watch("(width < 68.75rem)");

/** Whether fingers do the pressing. A field that takes the focus by itself would open the keyboard there, over half of the page. */
export const onTouch = () => matchMedia("(pointer: coarse)").matches;
