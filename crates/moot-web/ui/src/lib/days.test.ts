import { afterEach, expect, test, vi } from "vitest";
import { between, dayAt, isDay, startOf } from "./days";

afterEach(() => vi.unstubAllEnvs());

test("a day is a whole one that is there", () => {
  for (const day of ["2026-03-02", "2024-02-29", "1999-12-31"]) expect(isDay(day), day).toBe(true);
  for (const day of ["", "7", "0002-03-02", "2026-3-2", "2026-13-01", "2026-03-02T10:00"]) expect(isDay(day), day).toBe(false);
});

test("both days count, from midnight to midnight where one is, also when the clock changes", () => {
  for (const zone of ["UTC", "Asia/Tokyo", "America/New_York"]) {
    vi.stubEnv("TZ", zone);
    const { from, to } = between("2026-03-07", "2026-03-08"); // the night to the 8th is an hour shorter in New York
    expect([new Date(from!).toString().slice(0, 21), new Date(to!).toString().slice(0, 21)], zone).toEqual(["Sat Mar 07 2026 00:00", "Mon Mar 09 2026 00:00"]);
    expect([dayAt(from!), dayAt(to! - 1), dayAt(from!, -7)], zone).toEqual(["2026-03-07", "2026-03-08", "2026-02-28"]);
  }
});

test("the wrong way round is the right way round, and one that is empty leaves its side open", () => {
  expect(between("2026-03-08", "2026-03-07")).toEqual(between("2026-03-07", "2026-03-08"));
  expect(between("2026-03-07", "")).toEqual({ from: startOf("2026-03-07"), to: null });
  expect(between("", "2026-03-07")).toEqual({ from: null, to: startOf("2026-03-08") });
  expect(between("", "")).toEqual({ from: null, to: null });
});
