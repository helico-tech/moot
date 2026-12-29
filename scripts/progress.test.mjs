// Run with node --test scripts/progress.test.mjs; never edits the real progress file.
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";

test("add-story keeps the release last and refuses duplicate or invalid stories", () => {
  const folder = mkdtempSync(join(tmpdir(), "moot-progress-"));
  try {
    mkdirSync(join(folder, "scripts"));
    mkdirSync(join(folder, "work"));
    const script = join(folder, "scripts/progress.mjs");
    const file = join(folder, "work/progress.json");
    copyFileSync(new URL("./progress.mjs", import.meta.url), script);
    writeFileSync(file, JSON.stringify({ milestones: [
      { id: "M5.5", stories: [{ id: "M5.5-07", release: true }] },
      { id: "M6", stories: [] },
    ] }));
    const run = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: "utf8" });
    assert.equal(run("add-story", "M5.5-08", "Serve only").status, 0);
    const added = readFileSync(file, "utf8");
    const stories = JSON.parse(added).milestones[0].stories;
    assert.equal(stories[0].id, "M5.5-08");
    assert.equal(stories[0].status, "todo");
    assert.equal(stories[1].release, true);
    for (const [id, title] of [["M5.5-08", "Duplicate"], ["bad", "Invalid"], ["M99-01", "Missing milestone"], ["M6-01", " "]]) {
      assert.equal(run("add-story", id, title).status, 2);
      assert.equal(readFileSync(file, "utf8"), added);
    }
    assert.equal(run("add-story", "M6-01", "First story").status, 0);
    assert.equal(JSON.parse(readFileSync(file, "utf8")).milestones[1].stories[0].id, "M6-01");
    assert.equal(run("drop-story", "M5.5-07", "Release").status, 2);
    assert.equal(run("story", "M5.5-08", "doing").status, 0);
    assert.equal(run("drop-story", "M5.5-08", "Started").status, 2);
    assert.equal(run("drop-story", "M6-01", "Out of scope").status, 0);
    const result = JSON.parse(readFileSync(file, "utf8"));
    assert.deepEqual(result.milestones[1].stories, []);
    assert.equal(result.log[0].text, "M6-01 dropped: Out of scope");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
