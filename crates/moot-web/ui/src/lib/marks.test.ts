import { expect, test } from "vitest";
import { excerpt, isEnough, marked, type Piece } from "./marks";

/** What is found stands between brackets. */
const seen = (pieces: Piece[]) => pieces.map(({ text, found }) => (found ? `[${text}]` : text)).join("");
const marks = (text: string, typed: string) => seen(marked(text, typed));

test("what the server finds is marked", () => {
  expect(marks("The frames are here, and one Frame more", "frame")).toBe("The [frames] are here, and one [Frame] more");
  expect(marks("A subframe is none", "frame")).toBe("A subframe is none");
  expect(marks("The rack is on Friday", 'friday "the rack"')).toBe("[The rack] is on [Friday]");
  expect(marks("on Friday, on fridays", '"on friday"')).toBe("[on Friday], on fridays");
  expect(marks("on Friday, on fridays", "“on friday”")).toBe("[on Friday], on fridays");
  expect(marks('say "hello', '"hello')).toBe('say "[hello]');
  expect(marks("Près de l’École", "ecole pres")).toBe("[Près] de l’[École]");
  expect(marks("e\u0301cole", "école")).toBe("[e\u0301cole]");
  expect(marks("a foo-bar, no foo bat", "foo-ba")).toBe("a [foo-bar], no [foo bat]");
  expect(marks("NOT near", "NOT NEAR( * \" -")).toBe("[NOT] [near]");
  expect(marks("a.b (c) [d]", ".*")).toBe("a.b (c) [d]");
  // One in the other.
  expect(marks("the rack is", 'rack "the rack is"')).toBe("[the rack is]");
  expect(marks("", "a")).toBe("");
});

test("a long text starts shortly before what was found", () => {
  const long = `${"word ".repeat(100)}and the invoice is here ${"end ".repeat(300)}`, shown = seen(excerpt(long, "invoice"));
  expect(shown).toMatch(/^…(word ){6,7}and the \[invoice\] is here end/);
  expect(shown.length).toBeLessThan(620);
  expect(seen(excerpt("Hello,\n\nthe  invoice\tis here", "invoice"))).toBe("Hello, the [invoice] is here");
  expect(seen(excerpt(`${"x".repeat(500)}-invoice`, "invoice"))).toBe(`…${"x".repeat(39)}-[invoice]`);
  expect(seen(excerpt(`${"word ".repeat(100)}`, "none"))).toMatch(/^word word/);
  expect(excerpt(" ", "none")).toEqual([]);
});

test("two letters are enough", () => {
  for (const typed of ["fr", "a b", "x1", "會議", '"a b"']) expect(isEnough(typed), typed).toBe(true);
  for (const typed of ["", "f", "* f *", '"', "NEAR(".slice(4), "🎉🎉"]) expect(isEnough(typed), typed).toBe(false);
});
