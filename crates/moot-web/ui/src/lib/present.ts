import { useSyncExternalStore } from "react";

const subscribe = (changed: () => void) => {
  for (const name of ["focus", "blur"]) window.addEventListener(name, changed);
  document.addEventListener("visibilitychange", changed);
  return () => {
    for (const name of ["focus", "blur"]) window.removeEventListener(name, changed);
    document.removeEventListener("visibilitychange", changed);
  };
};
const now = () => !document.hidden && document.hasFocus();

/** Whether somebody is at this window: it shows, and it has the focus. */
export const usePresent = () => useSyncExternalStore(subscribe, now);
