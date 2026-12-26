import { expect, test } from "vitest";
import { groups, named, search } from "./emoji";
import { QUICK } from "./recent";
import { byShortName } from "./shortnames";

const found = (typed: string) => search(typed).map(({ emoji }) => emoji);

test("all of them are there once, in groups", () => {
  const all = groups.flatMap(({ items }) => items);
  expect(all.length).toBeGreaterThan(1800);
  expect(new Set(all.map(({ emoji }) => emoji)).size).toBe(all.length);
  expect(new Set(all.map(({ name }) => name)).size).toBe(all.length); // a screen reader tells them apart
  expect(groups.map(({ items }) => items[0]!.emoji)).toEqual(["😀", "🐵", "🍇", "🌍", "🎃", "👓", "🏧", "🏁"]);
  for (const emoji of QUICK) expect(named(emoji).short, emoji).not.toBe("");
  // The server takes 32 bytes.
  expect(all.filter(({ emoji }) => new TextEncoder().encode(emoji).length > 32)).toEqual([]);
});

test("a short name in full comes first, then those that start with it, then a word in one, and then keywords", () => {
  expect(found("heart")[0]).toBe("❤️");
  const heart = found("heart"), at = (emoji: string) => heart.indexOf(emoji);
  expect(at("😍")).toBeLessThan(at("💔")); // heart_eyes, broken_heart
  expect(heart).not.toContain("🎉");
  expect(found("party")).toContain("🎉"); // a keyword
  expect(found("party")[0]).toBe("🥳"); // partying_face
});

test("one types the name that it shows, or its short name, in any way", () => {
  for (const typed of ["thumbs up", " Thumbs  UP ", ":+1:", "+1", ":thumbsup"]) expect(found(typed)[0], typed).toBe("👍");
  expect(found("zzzz")).toEqual([]);
});

test("the composer offers each once, by its best name", () => {
  const names = byShortName("ta", 8).map(({ name }) => name);
  expect(names).toHaveLength(8);
  expect(names.every((name) => name.startsWith("ta"))).toBe(true);
  expect(names).toContain("tada");
  expect(byShortName("TADA", 8)).toEqual([{ name: "tada", emoji: "🎉" }]);
  expect(byShortName("thumbsup", 8)[0]).toEqual({ name: "thumbsup", emoji: "👍" });
  expect(byShortName("zzzz", 8)).toEqual([]);
});

test("one that the list does not know has itself for a name", () => expect(named("é")).toEqual({ emoji: "é", name: "é", short: "" }));
