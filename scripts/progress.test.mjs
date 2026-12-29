// Run with node --test scripts/progress.test.mjs; never edits the real progress file.
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";

test("planning inserts milestones and stories, keeps the release last and rejects invalid input", () => {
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
    assert.equal(run("add-milestone", "M5.7", "Configuration consistency", "0.10.0", "M6").status, 0);
    const planned = readFileSync(file, "utf8");
    const milestones = JSON.parse(planned).milestones;
    assert.deepEqual(milestones.map((m) => m.id), ["M5.5", "M5.7", "M6"]);
    assert.deepEqual(milestones[1], {
      id: "M5.7", title: "Configuration consistency", version: "0.10.0", status: "todo", release: null,
      gates: { ci: "pending", e2e: "pending", design: "pending", security: "pending" }, stories: [],
    });
    for (const args of [
      ["M5.7", "Duplicate", "0.11.0", "M6"],
      ["M5.8", "Duplicate version", "0.10.0", "M6"],
      ["bad", "Invalid", "0.11.0", "M6"],
      ["M5.8", " ", "0.11.0", "M6"],
      ["M5.8", "Invalid version", "next", "M6"],
      ["M5.8", "Missing target", "0.11.0", "M99"],
      ["M5.8", "No target", "0.11.0"],
    ]) {
      assert.equal(run("add-milestone", ...args).status, 2);
      assert.equal(readFileSync(file, "utf8"), planned);
    }
    assert.equal(run("add-story", "M5.7-06", "Release 0.10.0", "--release").status, 0);
    assert.equal(run("add-story", "M5.7-01", "Agree on the contract").status, 0);
    const withRelease = readFileSync(file, "utf8");
    const newStories = JSON.parse(withRelease).milestones[1].stories;
    assert.deepEqual(newStories.map((s) => s.id), ["M5.7-01", "M5.7-06"]);
    assert.equal(newStories[1].release, true);
    for (const flag of ["--release", "--invalid"]) {
      assert.equal(run("add-story", "M5.7-07", "Another release", flag).status, 2);
      assert.equal(readFileSync(file, "utf8"), withRelease);
    }
    assert.equal(run("add-story", "M5.7-05", "Site", "--ui").status, 0);
    const updated = JSON.parse(readFileSync(file, "utf8")).milestones[1].stories;
    assert.equal(updated[1].ui, true);
    assert.equal(updated[2].release, true);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
