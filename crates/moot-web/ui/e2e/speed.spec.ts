import { stat } from "node:fs/promises";
import { expect, test } from "./fixtures";
import { signIn } from "./person";
import { BINARY, Server } from "./server";

/*
 * The budgets of docs/design/testing.md, section 10, on the release binary: `just speed`. All rows are measured before
 * any can fail, so the table is always whole. Times are for an Apple silicon laptop.
 */

/** A KB is 1000 bytes. */
const KB = 1000;

test.use({ serve: { kind: "team" } });

test("the budgets hold", async ({ page, context, server }) => {
  await signIn(context, server);
  const rows: { what: string; measured: number; budget: number; unit: "ms" | "KB" | "MB" }[] = [];

  // The server of this test has already started once: the first time macOS looks through a new binary.
  const starts: number[] = [];
  for (let i = 0; i < 5; i++) {
    const begin = performance.now();
    const server = await Server.start({ kind: "team" });
    try {
      expect((await fetch(`${server.url}/healthz`)).status).toBe(200);
      starts.push(performance.now() - begin);
    } finally {
      await server.remove();
    }
  }
  rows.push({ what: "start to /healthz, demo, slowest of 5", measured: Math.max(...starts), budget: 300, unit: "ms" });

  await page.goto("/", { waitUntil: "networkidle" });
  const files = await page.evaluate(() =>
    (performance.getEntriesByType("resource") as PerformanceResourceTiming[]).map((file) => ({ url: file.name, bytes: file.encodedBodySize })));
  for (const [what, ending, budget] of [["JavaScript", ".js", 340], ["CSS", ".css", 20]] as const) {
    const sent = files.filter(({ url }) => url.endsWith(ending)).reduce((sum, { bytes }) => sum + bytes, 0);
    expect(sent, `${what} of the web app; is it in this binary?`).toBeGreaterThan(0);
    rows.push({ what: `${what} for the first screen, as sent`, measured: sent / KB, budget, unit: "KB" });
  }

  rows.push({ what: "the release binary", measured: (await stat(BINARY)).size / KB / KB, budget: 20, unit: "MB" });

  const line = (what: string, measured: string, budget: string) => `${what.padEnd(42)}${measured.padStart(12)}${budget.padStart(12)}`;
  const over = rows.filter(({ measured, budget }) => measured > budget);
  console.log(["", line("", "measured", "budget"), ...rows.map((row) =>
    line(row.what, `${row.measured.toFixed(1)} ${row.unit}`, `${row.budget} ${row.unit}`) + (over.includes(row) ? "  too much" : ""))].join("\n"));
  expect(over.map(({ what }) => what), "past the budget").toEqual([]);
});
