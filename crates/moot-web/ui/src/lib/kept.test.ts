import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { belongTo, drafts, dropDrafts, isOthers, keep, kept } from "./kept";

const disk = new Map<string, string>();
beforeEach(() => {
  disk.clear();
  vi.stubGlobal("localStorage", { getItem: (key: string) => disk.get(key) ?? null, setItem: (key: string, value: string) => disk.set(key, value), removeItem: (key: string) => disk.delete(key) });
});
afterEach(() => { vi.unstubAllGlobals(); });

test("a tab neither writes nor reads what is about a person once another tab has signed them out, or somebody else in", () => {
  belongTo(1);
  keep("draft.1", "hers");
  expect(kept("draft.1")).toBe("hers");

  for (const user of ["2", undefined]) {
    disk.clear();
    if (user) disk.set("moot.user", user);
    disk.set("moot.draft.1", "not hers");
    const before = [...disk];
    keep("draft.1", "typed after that");
    keep("draft.2", "typed after that");
    keep("draft.1", "");
    expect([...disk]).toEqual(before);
    expect(kept("draft.1")).toBeNull();

    keep("theme", "dark"); // that is about the browser
    expect(disk.get("moot.theme")).toBe("dark");
  }
});

test("a tab is somebody else's once another one has signed them in, and not when nobody is", () => {
  belongTo(1);
  expect(isOthers()).toBe(false);
  disk.set("moot.user", "2");
  expect(isOthers()).toBe(true);
  disk.clear(); // signed out: the server says so by itself
  expect(isOthers()).toBe(false);
});

test("what was being written in a channel goes with that in its threads, and nothing of another channel", () => {
  // What is in it are its own keys, as in a browser.
  vi.stubGlobal("localStorage", Object.create({
    getItem(this: Record<string, string>, key: string) { return this[key] ?? null; },
    setItem(this: Record<string, string>, key: string, value: string) { this[key] = value; },
    removeItem(this: Record<string, string>, key: string) { delete this[key]; },
  }));
  belongTo(1);
  for (const at of ["1", "1.7", "12", "12.1"]) keep(`draft.${at}`, "text");
  expect(new Set(drafts())).toEqual(new Set([1, 12]));
  dropDrafts(1);
  expect(["1", "1.7", "12", "12.1"].map((at) => kept(`draft.${at}`))).toEqual([null, null, "text", "text"]);
});
