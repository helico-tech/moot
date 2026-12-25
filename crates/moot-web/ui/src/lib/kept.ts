/* What this browser keeps: ui.md, section 3. Where storage is blocked it keeps nothing, and the app goes on. */

let owner: string | undefined; // who is signed in on this page

/** Keeps it until somebody signs out, and an empty text not at all. What is about a person only as long as it is all theirs: not after a sign-out, nor when another tab has somebody else. */
export function keep(key: string, value: string) {
  try {
    if (key !== "theme" && (!owner || localStorage.getItem("moot.user") !== owner)) return;
    if (value) localStorage.setItem(`moot.${key}`, value);
    else localStorage.removeItem(`moot.${key}`);
  } catch { /* blocked, or full */ }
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

/** From here on it is about this person. What somebody else has left goes, before anybody reads it. */
export function belongTo(user: number) {
  owner = String(user);
  if (kept("user") === owner) return;
  forget();
  try { localStorage.setItem("moot.user", owner); } catch { /* blocked */ }
}
