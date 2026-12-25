import { expect, test } from "vitest";
import { handleFrom } from "./handle";

test.each([
  ["Mia Larsen", "mia-larsen"],
  ["  Lucía  Fernández ", "lucia-fernandez"],
  ["Sam O'Neill", "sam-oneill"],
  ["Aiko Tanaka 田中愛子", "aiko-tanaka"],
  ["2 Fast", "fast"],
  ["Lee.", "lee"],
  ["عمر حداد", ""],
  ["", ""],
  [`${"a".repeat(31)} b`, "a".repeat(31)],
])("%s is @%s", (name, handle) => {
  expect(handleFrom(name)).toBe(handle);
});
