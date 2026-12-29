#!/usr/bin/env node
// The one writer of work/progress.json, which the Herdr panel shows. Run from anywhere:
//   node scripts/progress.mjs now "what is happening"
//   node scripts/progress.mjs phase design|build|done
//   node scripts/progress.mjs milestone M1 todo|doing|review|released
//   node scripts/progress.mjs story M1-03 todo|doing|review|done|blocked ["note"]
//   node scripts/progress.mjs title M1|M1-03 "new title"
//   node scripts/progress.mjs add-milestone M5.7 "Configuration consistency" 0.10.0 M6
//   node scripts/progress.mjs add-story M1-12 "new story title" [--release|--ui]
//   node scripts/progress.mjs drop-story M1-12 "reason"  (unstarted stories only)
//   node scripts/progress.mjs gate M1 ci|e2e|design|security pending|pass|fail
//   node scripts/progress.mjs release M1 v0.2.0 [brew]
//   node scripts/progress.mjs log "one line"
import { readFileSync, writeFileSync, renameSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const FILE = join(dirname(fileURLToPath(import.meta.url)), "..", "work", "progress.json");
const STATUS = {
  milestone: ["todo", "doing", "review", "released"],
  story: ["todo", "doing", "review", "done", "blocked"],
  gate: ["pending", "pass", "fail"],
  phase: ["design", "build", "done"],
};
const GATES = ["ci", "e2e", "design", "security"];

function fail(message) {
  console.error(`progress: ${message}`);
  process.exit(2);
}
function oneOf(kind, value) {
  if (!STATUS[kind].includes(value)) fail(`${kind} status must be one of ${STATUS[kind].join(", ")}, not "${value}"`);
  return value;
}

const [cmd, ...a] = process.argv.slice(2);
const p = JSON.parse(readFileSync(FILE, "utf8"));
const milestone = (id) => p.milestones.find((m) => m.id === id) ?? fail(`no milestone ${id}`);
const story = (id) => milestone(id.split("-")[0]).stories.find((s) => s.id === id) ?? fail(`no story ${id}`);
const log = (text) => {
  p.log = [{ at: new Date().toISOString(), text }, ...(p.log ?? [])].slice(0, 30);
};

if (cmd === "now") {
  p.now = a[0] ?? "";
} else if (cmd === "phase") {
  p.phase = oneOf("phase", a[0]);
  log(`phase: ${a[0]}`);
} else if (cmd === "milestone") {
  milestone(a[0]).status = oneOf("milestone", a[1]);
  log(`${a[0]} ${a[1]}`);
} else if (cmd === "story") {
  const s = story(a[0]);
  s.status = oneOf("story", a[1]);
  if (a[2] !== undefined) s.note = a[2];
  log(`${a[0]} ${a[1]}${a[2] ? `: ${a[2]}` : ""}`);
} else if (cmd === "add-milestone") {
  const [id, title, version, before] = a;
  if (!/^M\d+(?:\.\d+)?$/.test(id ?? "") || !title?.trim() || !/^\d+\.\d+\.\d+$/.test(version ?? "")) {
    fail("add-milestone needs a milestone id, title, version and the milestone to insert before");
  }
  if (p.milestones.some((m) => m.id === id || m.version === version)) fail("milestone id or version already exists");
  const index = p.milestones.indexOf(milestone(before));
  p.milestones.splice(index, 0, {
    id, title, version, status: "todo", release: null,
    gates: Object.fromEntries(GATES.map((gate) => [gate, "pending"])), stories: [],
  });
  log(`${id} planned for ${version}: ${title}`);
} else if (cmd === "add-story") {
  const [id, title, flag] = a;
  if (a.length > 3 || ![undefined, "--release", "--ui"].includes(flag)) fail("add-story accepts --release or --ui");
  const release = flag === "--release";
  if (!/^M\d+(?:\.\d+)?-\d+$/.test(id ?? "") || !title?.trim()) fail("add-story needs a story id and a title");
  const m = milestone(id.split("-")[0]);
  if (m.stories.some((s) => s.id === id)) fail(`story ${id} already exists`);
  const index = m.stories.findIndex((s) => s.release);
  if (release && index >= 0) fail(`milestone ${m.id} already has a release story`);
  m.stories.splice(index < 0 ? m.stories.length : index, 0, {
    id, title, status: "todo", note: "", ui: flag === "--ui", ...(release ? { release: true } : {}),
  });
  log(`${id} planned: ${title}`);
} else if (cmd === "drop-story") {
  const [id, reason] = a;
  if (!id || !reason?.trim()) fail("drop-story needs a story id and a reason");
  const s = story(id);
  const m = milestone(id.split("-")[0]);
  if (s.release || s.status !== "todo" || m.status === "released") fail("only unstarted, non-release stories can be dropped");
  m.stories.splice(m.stories.indexOf(s), 1);
  log(`${id} dropped: ${reason}`);
} else if (cmd === "title") {
  const [id, title] = a;
  if (!id || !title?.trim()) fail("title needs an id and a title");
  const item = id.includes("-") ? story(id) : milestone(id);
  item.title = title;
} else if (cmd === "gate") {
  if (!GATES.includes(a[1])) fail(`gate must be one of ${GATES.join(", ")}`);
  milestone(a[0]).gates[a[1]] = oneOf("gate", a[2]);
  log(`${a[0]} ${a[1]} ${a[2]}`);
} else if (cmd === "release") {
  const m = milestone(a[0]);
  m.release = { tag: a[1] ?? fail("release needs a tag"), brew: a[2] === "brew" };
  m.status = "released";
  log(`${a[0]} released as ${a[1]}${a[2] === "brew" ? ", in Homebrew" : ""}`);
} else if (cmd === "log") {
  log(a[0] ?? fail("log needs a line"));
} else {
  fail("unknown command; read the top of scripts/progress.mjs");
}

p.updated = new Date().toISOString();
// Write beside the file and rename, so the panel never reads half a file.
writeFileSync(`${FILE}.tmp`, `${JSON.stringify(p, null, 2)}\n`);
renameSync(`${FILE}.tmp`, FILE);
