import { expect, test } from "vitest";
import { step } from "./grid";

/* Two groups, 3 in a row:  0 1 2 / 3 4 | 5 6 7 / 8 */
const go = (at: number, key: string) => step([5, 4], at, `Arrow${key}`, 3);

test.each([
  [0, "Left", 0], [4, "Right", 5], [8, "Right", 8], [5, "Left", 4],
  [0, "Down", 3], [2, "Down", 4], [3, "Down", 5], [4, "Down", 6], [7, "Down", 8], [8, "Down", 8],
  [1, "Up", 1], [4, "Up", 1], [8, "Up", 5], [5, "Up", 3], [7, "Up", 4],
])("from %i %s is %i", (at, key, to) => expect(go(at, key)).toBe(to));
