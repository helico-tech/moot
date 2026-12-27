import { expect, test } from "vitest";
import { slideOf } from "./slide";

const PUSH = 1, BACK = -1, REPLACE = 0;

test.each([
  ["/test/", "/test/c/1", PUSH, "in"],
  ["/test/c/1", "/test/c/1/t/5", PUSH, "in"],
  ["/test/c/1/people", "/test/c/1/u/2", PUSH, "in"],
  ["/test/c/1/u/2", "/test/settings/profile", PUSH, "in"],
  ["/test/channels", "/test/c/1", PUSH, "in"],
  ["/test/c/1", "/test/", BACK, "out"],
  ["/test/c/1/u/2", "/test/c/1/people", BACK, "out"],
  ["/test/", "/test/c/1", PUSH, "in"], // the browser's Forward too
  ["/test/c/1", "/test/", REPLACE, "out"], // the arrow, on the first page of a visit
  ["/test/settings/account", "/test/settings", REPLACE, "out"],
  ["/test/c/general", "/test/c/1", REPLACE, undefined],
  ["/test/c/1/t/5", "/test/c/1/t/6", REPLACE, undefined],
  ["/test/c/1", "/test/c/1", PUSH, undefined], // to a message on the same page
  // Never from one conversation to another.
  ["/test/c/1", "/test/c/2", PUSH, undefined],
  ["/test/c/2", "/test/c/1/t/5", BACK, undefined],
])("from %s to %s, by %i: %s", (from, to, by, way) => {
  expect(slideOf(from, to, by)).toBe(way);
});
