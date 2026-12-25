import { expect, test } from "vitest";
import { asName } from "./ChannelForm";

test("a name takes its form while it is typed", () => {
  for (const [typed, name] of [["Next Plans", "next-plans"], [" # Summer \t Fair", "summer-fair"], ["ÉTÉ", "été"], ["plans ", "plans-"], ["a-b_2", "a-b_2"], ["#", ""], ["", ""]] as const) {
    expect(asName(typed), typed).toBe(name);
  }
  expect(asName(asName("A  b"))).toBe(asName("A  b"));
});
