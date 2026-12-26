import { expect, test } from "vitest";
import { typedAt } from "./typed";

test.each([
  ["@", { sign: "@", name: "", from: 0 }],
  ["hi @be", { sign: "@", name: "be", from: 3 }],
  ["one\n#été", { sign: "#", name: "été", from: 4 }],
  ["```\na\n```\n@b", { sign: "@", name: "b", from: 10 }],
  ["hi @be ", undefined],
  ["mail anna@be", undefined],
  ["(@be", undefined],
  ["## ", undefined],
  ["```js\n @be", undefined],
  ["", undefined],
])("at the end of %j", (text, typed) => expect(typedAt(text, text.length)).toEqual(typed));

test("only what is before the caret counts", () => expect(typedAt("hi @ben", 5)).toEqual({ sign: "@", name: "b", from: 3 }));
