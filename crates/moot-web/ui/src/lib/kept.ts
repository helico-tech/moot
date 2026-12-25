/* What this browser keeps: ui.md, section 3. Where storage is blocked it keeps nothing, and the app goes on. */

let owner: string | undefined; // who is signed in on this page

/** What is about a person is read and written only as long as it is all theirs: not after a sign-out, nor when another tab has somebody else. */
const ours = () => owner !== undefined && localStorage.getItem("moot.user") === owner;

/** Keeps it until somebody signs out, and an empty text not at all. The theme is about the browser, and always kept. */
export function keep(key: string, value: string) {
  try {
    if (key !== "theme" && !ours()) return;
    if (value) localStorage.setItem(`moot.${key}`, value);
    else localStorage.removeItem(`moot.${key}`);
  } catch { /* blocked, or full */ }
}

/** What is kept about the person who is signed in. The theme is read by public/theme.js. */
export function kept(key: string) {
  try { return ours() ? localStorage.getItem(`moot.${key}`) : null; } catch { return null; }
}

/** All of it that is about a person. */
function personal() {
  try { return Object.keys(localStorage).filter((key) => key.startsWith("moot.") && key !== "moot.theme"); } catch { return []; }
}

/** The channels that something was being written in. */
export const drafts = () => personal().filter((key) => /^moot\.draft\.\d+$/.test(key) && kept(key.slice(5)) !== null).map((key) => Number(key.slice(11)));

/** Whether somebody was signed in here, and did not sign out. */
export const inUse = () => personal().length > 0;

/** For whoever signs out. */
export function forget() {
  for (const key of personal()) localStorage.removeItem(key);
}

/** From here on it is about this person. What somebody else has left goes, before anybody reads it. */
export function belongTo(user: number) {
  owner = String(user);
  try {
    if (ours()) return;
    forget();
    localStorage.setItem("moot.user", owner);
  } catch { /* blocked */ }
}

/** Whether another tab has signed in somebody else. This one may have slept, and heard nothing of it. */
export function isOthers() {
  try {
    const user = localStorage.getItem("moot.user");
    return owner !== undefined && user !== null && user !== owner;
  } catch { return false; }
}
