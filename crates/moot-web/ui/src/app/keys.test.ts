import { expect, test } from "vitest";
import { SHORTCUTS } from "./keys";

const keysOf = ({ list }: (typeof SHORTCUTS)[number]) => list.flatMap(({ keys }) => keys);

test("no two shortcuts clash in one place", () => {
  const [everywhere, ...places] = SHORTCUTS;
  expect(places.length).toBeGreaterThan(0);
  for (const place of places) {
    const all = [...keysOf(everywhere!), ...keysOf(place)];
    expect(all, place.where).toEqual([...new Set(all)]);
  }
});
