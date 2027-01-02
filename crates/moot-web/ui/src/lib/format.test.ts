import { afterEach, describe, expect, test } from "vitest";
import { ago, count, date, day, lastUsed, moment, names, sameDay, shortTime, size, time, until } from "./format";

const now = new Date(2026, 2, 12, 14, 30).getTime(), MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;

test("a date is the same in every browser, has the year when it is another one, and stays on one line", () => {
  expect(date(new Date(2026, 11, 31, 23, 59).getTime(), now)).toBe("31\u00a0December");
  expect(date(new Date(2027, 0, 1).getTime(), now)).toBe("1\u00a0January\u00a02027");
  expect(date(new Date(2025, 2, 2).getTime(), now)).toBe("2\u00a0March\u00a02025");
});

test("when something was last used", () => {
  expect(lastUsed(now - MINUTE, now)).toBe("Last used today");
  expect(lastUsed(now - DAY, now)).toBe("Last used yesterday");
  expect(lastUsed(new Date(2026, 2, 2).getTime(), now)).toBe("Last used 2\u00a0March");
  expect(lastUsed(new Date(2025, 2, 2).getTime(), now)).toBe("Last used 2\u00a0March\u00a02025");
});

test("how long ago", () => {
  const now = Date.UTC(2026, 2, 2, 9, 20), all = [[-5000, "just now"], [59_999, "just now"], [60_000, "1 minute ago"], [599_999, "9 minutes ago"]] as const;
  for (const [since, words] of all) expect(ago(now - since, now), `${since} ms`).toBe(words);
});

test("how long until then", () => {
  const all: [number, string][] = [
    [30 * DAY, "in 30 days"], [7 * DAY - 1, "in 7 days"], [6 * DAY, "in 6 days"], [DAY, "in 1 day"], [DAY - 1, "in 1 day"],
    [23 * HOUR, "in 23 hours"], [HOUR, "in 1 hour"], [59 * MINUTE, "in 59 minutes"], [MINUTE, "in 1 minute"], [1, "in 1 minute"], [-DAY, "in 1 minute"],
  ];
  for (const [left, words] of all) expect(until(now + left, now), `${left} ms`).toBe(words);
});

test("a time has the browser's own form, and without AM or PM where there is no room", () => {
  const at = new Date(2026, 2, 12, 9, 5).getTime(), late = new Date(2026, 2, 12, 22, 24).getTime();
  expect([time(at, "en-GB"), time(late, "en-GB"), time(at, "nl-NL")]).toEqual(["09:05", "22:24", "09:05"]);
  expect([time(at, "en-US"), time(late, "en-US")].map((text) => text.replace(/\s/, " "))).toEqual(["9:05 AM", "10:24 PM"]); // which space it is differs
  expect([shortTime(late, "en-GB"), shortTime(late, "en-US"), shortTime(late, "ko-KR")]).toEqual(["22:24", "10:24", "10:24"]);
});

describe("in the zone of the browser", () => {
  const home = process.env.TZ;
  afterEach(() => { if (home === undefined) delete process.env.TZ; else process.env.TZ = home; });

  // One moment, half past eleven at night on a Thursday in London, seen from three places.
  const at = Date.UTC(2026, 2, 12, 23, 30);
  test.each([
    ["UTC", "23:30", "Thursday, 12 March 2026, 23:30", Date.UTC(2026, 2, 13, 0, 0)],
    ["Asia/Tokyo", "08:30", "Friday, 13 March 2026, 08:30", Date.UTC(2026, 2, 13, 15, 0)],
    ["America/New_York", "19:30", "Thursday, 12 March 2026, 19:30", Date.UTC(2026, 2, 13, 4, 0)],
  ])("%s", (zone, clock, whole, midnight) => {
    process.env.TZ = zone;
    expect(time(at, "en-GB")).toBe(clock);
    expect(moment(at, "en-GB").replaceAll("\u00a0", " ")).toBe(whole);
    // The next midnight there is what makes it yesterday.
    expect([sameDay(at, midnight - 1), sameDay(at, midnight)]).toEqual([true, false]);
    expect([day(at, at), day(at, midnight - 1), day(at, midnight), day(at, midnight + DAY - 1)]).toEqual(["Today", "Today", "Yesterday", "Yesterday"]);
    expect(day(at, midnight + DAY)).toBe(whole.slice(0, whole.indexOf(" 2026")).replace(/ (?=March)/, "\u00a0"));
    expect(day(at, midnight + 365 * DAY)).toMatch(/ 2026$|\u00a02026$/);
  });

  test("on the days when the clock changes", () => {
    process.env.TZ = "America/New_York";
    const saturday = new Date(2026, 2, 7, 12).getTime(), sunday = new Date(2026, 2, 8).getTime(), monday = new Date(2026, 2, 9).getTime();
    expect(monday - sunday).toBe(23 * HOUR);
    expect([day(saturday, sunday), day(sunday, monday), day(saturday, monday)]).toEqual(["Yesterday", "Yesterday", "Saturday, 7\u00a0March"]);
  });
});

test("counts, sizes and lists of names", () => {
  expect([0, 1, 99, 100, 5000].map(count)).toEqual(["0", "1", "99", "99+", "99+"]);
  const sizes: [number, string][] = [
    [0, "0 bytes"], [1, "1 byte"], [999, "999 bytes"], [1000, "1 KB"], [12_345, "12 KB"], [999_499, "999 KB"], [999_999, "1 MB"],
    [1_440_000, "1.4 MB"], [2_000_000, "2 MB"], [9_990_000, "10 MB"], [52_428_800, "52 MB"], [5e9, "5 GB"], [5e12, "5000 GB"],
  ];
  for (const [bytes, words] of sizes) expect(size(bytes), `${bytes}`).toBe(words);
  expect([names([]), names(["Daan"]), names(["Priya", "Daan"]), names(["Daan", "Priya", "you"])]).toEqual(["", "Daan", "Priya and Daan", "Daan, Priya and you"]);
});
