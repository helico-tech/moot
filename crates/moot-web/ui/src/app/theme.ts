export type Theme = "system" | "light" | "dark";
declare global {
  interface Window { applyTheme: (theme: Theme) => void } // public/theme.js, which also sets it before the first paint
}

export function getTheme(): Theme {
  const theme = document.documentElement.dataset.theme;
  return theme === "light" || theme === "dark" ? theme : "system";
}

/** For this browser, and kept in it. */
export function setTheme(theme: Theme) {
  window.applyTheme(theme);
  try { localStorage.setItem("moot.theme", theme); } catch { /* storage blocked: it holds until the page is closed */ }
}
