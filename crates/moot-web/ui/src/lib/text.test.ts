import { expect, test } from "vitest";
import { block, length } from "./text";

test("a text is cleaned as the server does it", () => {
  // The cases of crates/moot-server/src/text.rs, and long runs that must not take long.
  for (const [typed, text] of [
    ["hi", "hi"], ["  \n\t ", ""], ["", ""], ["\n \n  code\n    more\n\n", "  code\n    more"], ["one\r\ntwo\rthree", "one\ntwo\nthree"],
    ["a\u0000b\u0007c\td\u009f", "abc\td"], [" \u00a0x\u00a0\u2003", " \u00a0x"], [`a${" ".repeat(200_000)}b`, `a${" ".repeat(200_000)}b`],
  ] as const) expect(block(typed)).toBe(text);
});

test("a length is of characters, as people count them", () => {
  expect([length("day"), length("🎉🎉"), length("é")]).toEqual([3, 2, 1]);
});
