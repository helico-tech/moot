/* What this browser keeps: ui.md, section 3. Where storage is blocked it keeps nothing, and the app goes on. */

export function keep(key: string, value: string) {
  try { localStorage.setItem(`moot.${key}`, value); } catch { /* blocked */ }
}

export function kept(key: string) {
  try { return localStorage.getItem(`moot.${key}`); } catch { return null; }
}

/** All of it that is about a person. The theme is about the browser. */
function personal() {
  try { return Object.keys(localStorage).filter((key) => key.startsWith("moot.") && key !== "moot.theme"); } catch { return []; }
}

/** Whether somebody was signed in here, and did not sign out. */
export const inUse = () => personal().length > 0;

/** For whoever signs out. */
export function forget() {
  for (const key of personal()) localStorage.removeItem(key);
}
