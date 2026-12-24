import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { IN_BETWEEN, MILESTONE, screens, SWEPT } from "../e2e/shots/screens";

const page = readFileSync(new URL("../../../../docs/design/ui.md", import.meta.url), "utf8");
const table = page.slice(page.indexOf("\n## 10. Screen catalogue"), page.indexOf("\n## 11."));
/** Every row of the screen catalogue: its id, and the milestone that builds it. */
const rows = new Map([...table.matchAll(/^\| `([a-z-]+\/[a-z-]+)` \|.*\| M(\d+) \|$/gm)].map((m) => [m[1]!, Number(m[2])]));
const built = screens.map(({ id }) => id);

test("the catalogue is read whole", () => {
  expect(rows.size).toBe(table.split("\n").filter((line) => line.startsWith("| `")).length);
  expect(rows.get("kit/messages")).toBe(1);
});

test("every screen that is photographed is a row of the catalogue, once", () => {
  expect(built.filter((id) => !rows.has(id))).toEqual([]);
  expect(built).toEqual([...new Set(built)]);
  expect([...SWEPT, ...IN_BETWEEN].filter((id) => !rows.has(id))).toEqual([]);
});

test("every row up to MILESTONE is photographed", () => {
  const last = MILESTONE === null ? -1 : Number(MILESTONE.slice(1));
  expect([...rows].filter(([id, milestone]) => milestone <= last && !built.includes(id)).map(([id]) => id)).toEqual([]);
});
