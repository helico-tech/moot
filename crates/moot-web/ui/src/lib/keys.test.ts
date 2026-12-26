import { expect, test } from "vitest";
import { pressed, shortcut } from "./keys";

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

const NONE = { code: "", altKey: false, ctrlKey: false, metaKey: false, shiftKey: false };
const CTRL = { ...NONE, ctrlKey: true }, CMD = { ...NONE, metaKey: true };
test.each([
  ["Mod+K", { ...CTRL, key: "k" }, false, true],
  ["Mod+K", { ...CTRL, key: "K" }, false, true], // Caps Lock
  ["Mod+K", { ...CTRL, key: "k" }, true, false], // on a Mac that deletes to the end of the line
  ["Mod+K", { ...CMD, key: "k" }, true, true],
  ["Mod+K", { ...CTRL, key: "k", shiftKey: true }, false, false],
  ["Mod+K", { ...CTRL, key: "k", altKey: true }, false, false], // AltGr
  ["Mod+K", { ...CTRL, key: "л", code: "KeyK" }, false, true],
  ["Mod+K", { ...NONE, key: "k" }, false, false],
  ["Mod+/", { ...CTRL, key: "/", shiftKey: true, code: "Digit7" }, false, true],
  ["Alt+Up", { ...NONE, key: "ArrowUp", altKey: true }, false, true],
  ["Up", { ...NONE, key: "ArrowUp", altKey: true }, false, false],
  ["Shift+F6", { ...NONE, key: "F6", shiftKey: true }, false, true],
  ["F6", { ...NONE, key: "F6", shiftKey: true }, false, false],
  ["Delete", { ...NONE, key: "Backspace" }, true, true],
  ["Delete", { ...NONE, key: "Backspace" }, false, false],
])("%s: %j, on an Apple system %s: %s", (keys, event, apple, is) => {
  expect(pressed(event, keys, apple)).toBe(is);
});
