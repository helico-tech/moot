/** Whether this is an Apple system, where Mod is ⌘ and not Ctrl. */
export const onApple = /Mac|iPhone|iPad/.test(navigator.platform);

const MODIFIERS = [["Alt", "⌥"], ["Shift", "⇧"], ["Mod", "⌘"]] as const; // in the order in which Apple writes them
const ARROWS: Record<string, string> = { Up: "↑", Down: "↓" };

/** A shortcut as this system writes it: "Mod+Shift+K" is ⇧⌘K, or Ctrl Shift K. */
export function shortcut(keys: string, apple = onApple) {
  const held = keys.split("+"), last = held.pop()!, key = ARROWS[last] ?? last;
  if (!apple) return [...held.map((name) => (name === "Mod" ? "Ctrl" : name)), key].join(" ");
  return MODIFIERS.filter(([name]) => held.includes(name)).map(([, sign]) => sign).join("") + key;
}

type Press = Pick<KeyboardEvent, "key" | "code" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey">;
const NAMES: Record<string, string> = { ArrowUp: "Up", ArrowDown: "Down", Escape: "Esc" };

/** Whether these keys were pressed, and no others: `pressed(event, "Mod+K")`. */
export function pressed({ key, code, altKey, ctrlKey, metaKey, shiftKey }: Press, keys: string, apple = onApple) {
  const held = keys.split("+"), last = held.pop()!, [mod, other] = apple ? [metaKey, ctrlKey] : [ctrlKey, metaKey];
  if (mod !== held.includes("Mod") || other || altKey !== held.includes("Alt")) return false;
  if (shiftKey !== held.includes("Shift") && last !== "/") return false; // on many keyboards that one needs Shift
  if (last === "Delete" && apple && key === "Backspace") return true; // the key on which a Mac has "delete"
  // Where the letters are not Latin ones, the key that stands in its place.
  const typed = /^[^\x00-\x7f]$/.test(key) ? code.replace(/^Key/, "") : NAMES[key] ?? key;
  return typed.toLowerCase() === last.toLowerCase();
}
