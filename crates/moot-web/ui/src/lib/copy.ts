/** Puts a text on the clipboard. On plain HTTP a browser has none for us: there the old way mostly works. Says whether it did. */
export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const el = document.createElement("span"), on = document.activeElement as HTMLElement | null;
    el.textContent = text;
    el.style.cssText = "position: fixed; user-select: text";
    document.body.append(el);
    getSelection()?.selectAllChildren(el);
    const done = document.execCommand("copy");
    el.remove();
    on?.focus(); // some browsers move the focus along with the selection
    return done;
  }
}
