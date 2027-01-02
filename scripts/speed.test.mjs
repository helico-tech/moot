import assert from "node:assert/strict";
import { test } from "node:test";
import { read, keepBest } from "./speed.mjs";

test("a rounded number does not make an over-budget row pass", () => {
  const row = (suffix) => read(`${"message.send".padEnd(50)}     10.0 ms       10 ms${suffix}`);
  const best = new Map();
  keepBest(best, row("  too much"));
  assert.equal(best.get("message.send").over, true);
  keepBest(best, row(""));
  keepBest(best, row("  too much"));
  assert.equal(best.get("message.send").over, false);
});
