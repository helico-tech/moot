import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { belongTo, isOthers, keep, kept, keptBy, keepTheme, lastWorkspace, unwrite, writtenIn } from "./kept";

const TEST = { id: 3, address: "test" }, OTHER = { id: 4, address: "other" };
const disk = new Map<string, string>();
beforeEach(() => {
  disk.clear();
  vi.stubGlobal("localStorage", { getItem: (key: string) => disk.get(key) ?? null, setItem: (key: string, value: string) => disk.set(key, value), removeItem: (key: string) => disk.delete(key) });
});
afterEach(() => { vi.unstubAllGlobals(); });

/** A storage whose keys can be asked for. */
function whole() {
  const all: Record<string, string> = {};
  vi.stubGlobal("localStorage", Object.defineProperties(all, {
    getItem: { value: (key: string) => all[key] ?? null }, setItem: { value: (key: string, value: string) => { all[key] = value; } }, removeItem: { value: (key: string) => { delete all[key]; } },
  }));
  return all;
}

test("each workspace has its own, and all of it goes when somebody else signs in", () => {
  const all = whole();
  keepTheme("dark");
  belongTo(1, TEST);
  keep("draft.1", "for the test");
  belongTo(1, OTHER);
  expect(kept("draft.1")).toBeNull();
  keep("draft.1", "for the other");
  expect(all).toEqual({ "moot.theme": "dark", "moot.user": "1", "moot.workspace": "other", "moot.3.draft.1": "for the test", "moot.4.draft.1": "for the other" });
  expect([lastWorkspace(1), lastWorkspace(2)]).toEqual(["other", null]);
  belongTo(2, TEST);
  expect(all).toEqual({ "moot.theme": "dark", "moot.user": "2", "moot.workspace": "test" });
});

test("what an account keeps in any workspace is found from every page, and only as its own", () => {
  whole();
  belongTo(1, OTHER);
  keep("push/other", "on");
  belongTo(1, TEST);
  keep("push/test", "off");
  expect(keptBy(1, "push/other", "on")).toBe(true);
  for (const [account, key] of [[2, "push/other"], [1, "push/test"], [1, "push/othe"], [1, "/other"]] as const) expect(keptBy(account, key, "on")).toBe(false);
  belongTo(2, TEST);
  expect(keptBy(1, "push/other", "on") || keptBy(2, "push/other", "on")).toBe(false);
});

test("a tab neither writes nor reads what is about a person once another tab has signed them out, or somebody else in", () => {
  belongTo(1, TEST);
  keep("draft.1", "hers");
  expect(kept("draft.1")).toBe("hers");

  for (const user of ["2", undefined]) {
    disk.clear();
    if (user) disk.set("moot.user", user);
    disk.set("moot.3.draft.1", "not hers");
    const before = [...disk];
    keep("draft.1", "typed after that");
    keep("draft.2", "typed after that");
    keep("draft.1", "");
    expect([...disk]).toEqual(before);
    expect(kept("draft.1")).toBeNull();

    keepTheme("dark"); // that is about the browser
    expect(disk.get("moot.theme")).toBe("dark");
  }
});

test("what was being written in one channel goes with it, also a reply and a change of a message, and nothing else does", () => {
  const all = whole();
  belongTo(1, TEST);
  for (const key of ["last", "draft.1", "draft.1.4", "edit.1.5", "draft.11", "draft.11.1", "edit.11.1"]) keep(key, "1");
  expect(writtenIn()).toEqual([1, 1, 1, 11, 11, 11]);
  all["moot.4.draft.1"] = "in another workspace";
  expect(writtenIn()).toHaveLength(6);
  unwrite(1);
  expect(Object.keys(all)).toEqual(["moot.user", "moot.workspace", "moot.3.last", "moot.3.draft.11", "moot.3.draft.11.1", "moot.3.edit.11.1", "moot.4.draft.1"]);
});

test("a tab is somebody else's once another one has signed them in, and not when nobody is", () => {
  belongTo(1, TEST);
  expect(isOthers()).toBe(false);
  disk.set("moot.user", "2");
  expect(isOthers()).toBe(true);
  disk.clear(); // signed out: the server says so by itself
  expect(isOthers()).toBe(false);
});
