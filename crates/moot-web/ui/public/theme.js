// Loaded in <head> before the first paint, as a file because the CSP allows no inline script.
// The two <meta name="theme-color"> hold --sidebar for light and for dark; a forced theme needs its own in both.
{
  const root = document.documentElement;
  const metas = Object.fromEntries(["light", "dark"].map((side) => [side, document.querySelector(`meta[name="theme-color"][media*="${side}"]`)]));
  const colour = { light: metas.light.content, dark: metas.dark.content };
  window.applyTheme = (theme) => {
    const forced = theme === "light" || theme === "dark" ? theme : null;
    if (forced) root.dataset.theme = forced;
    else delete root.dataset.theme;
    for (const side of ["light", "dark"]) metas[side].content = colour[forced ?? side];
  };
  try { window.applyTheme(localStorage.getItem("moot.theme")); } catch { /* storage blocked: follow the system */ }
  // Another tab chose one. Without a key it emptied everything.
  addEventListener("storage", ({ key, newValue }) => { if (key === "moot.theme" || key === null) window.applyTheme(newValue); });
}
