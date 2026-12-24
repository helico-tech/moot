import { expect, test } from "vitest";
import { shortcut } from "./keys";

test.each([
  ["Mod+K", "⌘K", "Ctrl K"],
  ["Mod+Shift+K", "⇧⌘K", "Ctrl Shift K"],
  ["Alt+Shift+Up", "⌥⇧↑", "Alt Shift ↑"],
  ["Mod+/", "⌘/", "Ctrl /"],
  ["Esc", "Esc", "Esc"],
])("%s is %s on Apple systems and %s elsewhere", (keys, apple, other) => {
  expect(shortcut(keys, true)).toBe(apple);
  expect(shortcut(keys, false)).toBe(other);
});
