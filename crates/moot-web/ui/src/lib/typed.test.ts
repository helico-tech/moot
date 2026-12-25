import { expect, test } from "vitest";
import { typedAt, wholeNameAt } from "./typed";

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
  ["nice :ta", { sign: ":", name: "ta", from: 5 }],
  ["(:+1", { sign: ":", name: "+1", from: 1 }],
  [":t", undefined],
  ["at 10:30", undefined],
  ["at :30", undefined],
  ["https://example.com:ta", undefined],
  ["```\n:ta", undefined],
])("at the end of %j", (text, typed) => expect(typedAt(text, text.length)).toEqual(typed));

test("only what is before the caret counts", () => expect(typedAt("hi @ben", 5)).toEqual({ sign: "@", name: "b", from: 3 }));

test.each([
  [":tada:", { emoji: "🎉", from: 0 }],
  ["one\nnice (:+1:", { emoji: "👍", from: 10 }],
  [":nothing:", undefined],
  [":constructor:", undefined],
  ["10:tada:", undefined],
  ["`:tada:", undefined],
  ["`a` :tada:", { emoji: "🎉", from: 4 }],
  ["```\n:tada:", undefined],
])("%j is an emoji in full or not", (text, whole) => expect(wholeNameAt(text, text.length)).toEqual(whole));
