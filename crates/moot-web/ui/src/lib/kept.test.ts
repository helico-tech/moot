import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { belongTo, isOthers, keep, kept, unwrite, writtenIn } from "./kept";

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

test("what was being written in one channel goes with it, also a reply and a change of a message, and nothing else does", () => {
  const all: Record<string, string> = {}; // its keys are asked for here
  vi.stubGlobal("localStorage", Object.defineProperties(all, {
    getItem: { value: (key: string) => all[key] ?? null }, setItem: { value: (key: string, value: string) => { all[key] = value; } }, removeItem: { value: (key: string) => { delete all[key]; } },
  }));
  belongTo(1);
  for (const key of ["last", "draft.1", "draft.1.4", "edit.1.5", "draft.11", "draft.11.1", "edit.11.1"]) keep(key, "1");
  expect(writtenIn()).toEqual([1, 1, 1, 11, 11, 11]);
  unwrite(1);
  expect(Object.keys(all)).toEqual(["moot.user", "moot.last", "moot.draft.11", "moot.draft.11.1", "moot.edit.11.1"]);
});

test("a tab is somebody else's once another one has signed them in, and not when nobody is", () => {
  belongTo(1);
  expect(isOthers()).toBe(false);
  disk.set("moot.user", "2");
  expect(isOthers()).toBe(true);
  disk.clear(); // signed out: the server says so by itself
  expect(isOthers()).toBe(false);
});
