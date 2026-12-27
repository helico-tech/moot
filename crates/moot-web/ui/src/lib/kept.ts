/* What this browser keeps: ui.md, section 3. Where storage is blocked it keeps nothing, and the app goes on. */

let owner: string | undefined; // the account that is signed in on this page
let place = ""; // `3.`, the id of its workspace: what one of them keeps another does not find

/** What is about a person is read and written only as long as it is all theirs: not after a sign-out, nor when another tab has somebody else. */
function ours() {
  try { return owner !== undefined && localStorage.getItem("moot.user") === owner; } catch { return false; }
}

const write = (key: string, value: string) => { if (value) localStorage.setItem(key, value); else localStorage.removeItem(key); };

/** Keeps it for this workspace until somebody signs out, and an empty text not at all. */
export function keep(key: string, value: string) {
  try { if (ours()) write(`moot.${place}${key}`, value); } catch { /* blocked, or full */ }
}

/** What is kept in this workspace about the person who is signed in. */
export function kept(key: string) {
  try { return ours() ? localStorage.getItem(`moot.${place}${key}`) : null; } catch { return null; }
}

/** Whether this account keeps that under this key in any workspace: for a page of the server or of another workspace. */
export function keptBy(account: number, key: string, value: string) {
  try {
    return localStorage.getItem("moot.user") === String(account) && personal().some((one) => /^moot\.\d+\.(.*)$/.exec(one)?.[1] === key && localStorage.getItem(one) === value);
  } catch { return false; }
}

/** The theme is about the browser, so it is always kept, and for every workspace. public/theme.js reads it. */
export function keepTheme(theme: string) {
  try { write("moot.theme", theme); } catch { /* blocked, or full */ }
}

/** All of it that is about a person. */
function personal() {
  try { return Object.keys(localStorage).filter((key) => key.startsWith("moot.") && key !== "moot.theme"); } catch { return []; }
}

/** What was being written in this workspace: each key, and the channel it is about. A message, a reply in a thread there, or a change of one. */
function written() {
  if (!ours()) return [];
  const start = `moot.${place}`;
  return personal().filter((key) => key.startsWith(start)).map((key) => key.slice(start.length))
    .map((key) => ({ key, channel: Number(/^(?:draft\.(\d+)(?:\.\d+)?|edit\.(\d+)\.\d+)$/.exec(key)?.slice(1).find(Boolean) ?? NaN) }))
    .filter(({ channel }) => !Number.isNaN(channel));
}

/** All of those channels. */
export const writtenIn = () => written().map(({ channel }) => channel);

/** Nobody may read here any more what was being written in this channel. */
export function unwrite(channel: number) {
  for (const one of written()) if (one.channel === channel) keep(one.key, "");
}

/** Whether somebody was signed in here, and did not sign out. */
export const inUse = () => personal().length > 0;

/** For whoever signs out. */
export function forget() {
  for (const key of personal()) localStorage.removeItem(key);
}

/** From here on it is about this account, in this workspace. What another account has left goes, before anybody reads it. */
export function belongTo(account: number, workspace: { id: number; address: string }) {
  owner = String(account);
  place = `${workspace.id}.`;
  try {
    if (!ours()) {
      forget();
      localStorage.setItem("moot.user", owner);
    }
    localStorage.setItem("moot.workspace", workspace.address);
  } catch { /* blocked */ }
}

/** The address of the workspace that this account had here last. */
export function lastWorkspace(account: number) {
  try { return localStorage.getItem("moot.user") === String(account) ? localStorage.getItem("moot.workspace") : null; } catch { return null; }
}

/** Whether another tab has signed in somebody else. This one may have slept, and heard nothing of it. */
export function isOthers() {
  try {
    const user = localStorage.getItem("moot.user");
    return owner !== undefined && user !== null && user !== owner;
  } catch { return false; }
}
