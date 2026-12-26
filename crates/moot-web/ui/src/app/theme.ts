import { useSyncExternalStore } from "react";
import { keepTheme } from "@/lib/kept";

export type Theme = "system" | "light" | "dark";
declare global {
  interface Window { applyTheme: (theme: Theme) => void } // public/theme.js, which also sets it before the first paint, and when another tab changes it
}

const root = document.documentElement;

function getTheme(): Theme {
  const { theme } = root.dataset;
  return theme === "light" || theme === "dark" ? theme : "system";
}

/** For this browser, and kept in it. */
export function setTheme(theme: Theme) {
  window.applyTheme(theme);
  keepTheme(theme);
}

const subscribe = (changed: () => void) => {
  const watch = new MutationObserver(changed);
  watch.observe(root, { attributeFilter: ["data-theme"] });
  return () => watch.disconnect();
};

export const useTheme = () => useSyncExternalStore(subscribe, getTheme);
