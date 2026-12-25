/* What a tab keeps until it is closed: a reload loses nothing, and no other tab sees it. A phone reloads by itself when one comes back from another app. Where storage is blocked it keeps nothing. */

/** An empty text is not kept at all. */
export function keepInTab(key: string, value: string) {
  try {
    if (value) sessionStorage.setItem(`moot.${key}`, value);
    else sessionStorage.removeItem(`moot.${key}`);
  } catch { /* blocked, or full */ }
}

export function keptInTab(key: string) {
  try { return sessionStorage.getItem(`moot.${key}`) ?? ""; } catch { return ""; }
}
