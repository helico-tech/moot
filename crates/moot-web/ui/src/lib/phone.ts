import { useSyncExternalStore } from "react";

const query = matchMedia("(width < 43.75rem)"); // the breakpoint of tokens.css

const subscribe = (changed: () => void) => {
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
};

/** Whether one pane shows at a time. Only for what a class cannot say: `max-sm:h-11` is enough for looks. */
export const usePhone = () => useSyncExternalStore(subscribe, () => query.matches);
