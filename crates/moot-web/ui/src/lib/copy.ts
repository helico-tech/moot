import { shortcut } from "./keys";
import { onTouch } from "./phone";

/** Puts a text on the clipboard. A browser can refuse that: says whether it did. */
export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch { return false; }
}

/** What the person does then, with the text that is selected for them. */
export const copyYourself = () => (onTouch() ? "Hold to copy" : `Press ${shortcut("Mod+C")}`);
