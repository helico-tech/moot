/** Puts a text on the clipboard. A browser can refuse that: says whether it did. */
export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch { return false; }
}
