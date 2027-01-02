// The speed budgets, for `just speed`: both tables, up to five times, until every row was within its budget once. What else
// this machine does can only make a time longer, so the lowest of a few is what moot itself needs. A row that is never within
// its budget fails, and so does a run without a table.
import { spawnSync } from "node:child_process";

const tables = {
  server: ["cargo", "test", "--release", "--locked", "-p", "moot-server", "--test", "speed", "--", "--ignored", "--nocapture"],
  // A Mac draws when its screen is ready for it, and late when that is locked, even an empty page. A container has no screen: that measures moot.
  browser: process.platform === "darwin" ? ["bash", "scripts/webkit.sh", "--speed"] : ["npm", "--prefix", "crates/moot-web/ui", "run", "speed"],
};
const ROW = /^(\S.{49}) *([\d.]+) (ms|KB|MB) +([\d.]+) \3( +too much)?$/;

/** The rows that a test printed. Its verdict is based on the number before rounding. */
export const read = (text) => text.split("\n").map((line) => ROW.exec(line)).filter(Boolean)
  .map(([, what, measured, unit, budget, over]) => ({ what: what.trim(), measured: Number(measured), unit, budget: Number(budget), over: !!over }));

export function keepBest(best, rows) {
  for (const row of rows) {
    const was = best.get(row.what);
    if (!was || (row.over === was.over ? row.measured < was.measured : !row.over)) best.set(row.what, row);
  }
}

if (import.meta.main) {
  let failed = false;
  for (const [name, [command, ...args]] of Object.entries(tables)) {
    const best = new Map();
    let over = [];
    for (let run = 1; run <= 5; run++) {
      const { status, stdout } = spawnSync(command, args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], maxBuffer: 1e8 });
      const rows = read(stdout);
      const overNow = rows.filter((row) => row.over);
      // Past a budget is the one failure that another run can take back.
      if (!rows.length || status === null || (status !== 0 && !overNow.length)) {
        console.log(stdout);
        process.exit(1);
      }
      keepBest(best, rows);
      over = [...best.values()].filter((row) => row.over);
      console.log(`${name}, run ${run}: ${overNow.map(({ what, measured, unit }) => `${what} ${measured} ${unit}`).join("; ") || "all within budget"}`);
      if (!over.length) break;
    }
    console.log(`\n${"".padEnd(50)}${"best".padStart(12)}${"budget".padStart(12)}`);
    for (const row of best.values()) console.log(`${row.what.padEnd(50)}${`${row.measured} ${row.unit}`.padStart(12)}${`${row.budget} ${row.unit}`.padStart(12)}${row.over ? "  too much" : ""}`);
    console.log("");
    failed ||= over.length > 0;
  }
  process.exit(failed ? 1 : 0);
}
