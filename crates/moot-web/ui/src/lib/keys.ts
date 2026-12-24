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
