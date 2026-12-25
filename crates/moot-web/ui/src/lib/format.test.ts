import { expect, test } from "vitest";
import { date, until } from "./format";

const now = new Date(2026, 2, 12, 14, 30).getTime(), MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;

test("a date is the same in every browser, and has the year when it is another one", () => {
  expect(date(new Date(2026, 11, 31, 23, 59).getTime(), now)).toBe("31 December");
  expect(date(new Date(2027, 0, 1).getTime(), now)).toBe("1 January 2027");
  expect(date(new Date(2025, 2, 2).getTime(), now)).toBe("2 March 2025");
});

test("how long until then", () => {
  const all: [number, string][] = [
    [30 * DAY, "in 30 days"], [7 * DAY - 1, "in 7 days"], [6 * DAY, "in 6 days"], [DAY, "in 1 day"], [DAY - 1, "in 1 day"],
    [23 * HOUR, "in 23 hours"], [HOUR, "in 1 hour"], [59 * MINUTE, "in 59 minutes"], [MINUTE, "in 1 minute"], [1, "in 1 minute"], [-DAY, "in 1 minute"],
  ];
  for (const [left, words] of all) expect(until(now + left, now), `${left} ms`).toBe(words);
});
