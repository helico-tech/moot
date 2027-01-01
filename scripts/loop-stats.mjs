// How the development loop does, from what Claude Code, Pi and GitHub wrote down. No model, no cost.
//   just stats                since the last release
//   just stats v0.10.1        since a tag, a commit or a date (2027-01-01)
//   just stats v0.10.1 --record 0.11.0     also adds its line to work/loop.md
import { execFileSync } from "node:child_process";
import { appendFileSync, createReadStream, existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";
import { createInterface } from "node:readline";

const words = process.argv.slice(2), at = words.indexOf("--record");
const name = at < 0 ? undefined : words.splice(at, 2)[1];
if (at >= 0 && !name) throw Error("--record needs a name, such as the version");
const run = (command, ...args) => { try { return execFileSync(command, args, { encoding: "utf8", maxBuffer: 64e6, stdio: ["ignore", "pipe", "ignore"] }).trim(); } catch { return ""; } };
const git = (...args) => run("git", ...args);

const from = words[0] ?? git("describe", "--tags", "--abbrev=0", "--match", "v*");
const since = /^\d{4}-\d\d-\d\d/.test(from) ? Date.parse(from) : Number(git("log", "-1", "--format=%ct", from)) * 1000;
if (!since) throw Error(`No tag, commit or date: ${from}`);

// ---- tokens: each answer of a model once, also when a session was copied or resumed
const repo = dirname(git("rev-parse", "--path-format=absolute", "--git-common-dir"));
const plain = (path) => path.replace(/[^A-Za-z0-9]+/g, "-").replace(/^-|-$/g, "");
const own = (folder) => {
  const it = plain(folder), here = plain(repo);
  // The repository, its worktrees, and the ones that Orca makes elsewhere.
  return it === here || it.startsWith(`${here}-worktrees-`) || it.startsWith(`${here}-claude-worktrees-`) || it.includes(`-orca-workspaces-${basename(repo)}-`);
};
const logs = [join(homedir(), ".claude/projects"), join(homedir(), ".pi/agent/sessions")].filter(existsSync)
  .flatMap((root) => readdirSync(root).filter(own).flatMap((folder) => readdirSync(join(root, folder), { recursive: true })
    .filter((file) => file.endsWith(".jsonl")).map((file) => join(root, folder, file))))
  .filter((file) => statSync(file).mtimeMs >= since);
const answers = new Map(), sessions = new Set();
for (const file of logs) {
  for await (const line of createInterface({ input: createReadStream(file) })) {
    if (!line.includes('"usage"')) continue;
    let entry;
    try { entry = JSON.parse(line); } catch { continue; }
    const { message } = entry, u = message?.usage;
    if (message?.role !== "assistant" || !u || !(Date.parse(entry.timestamp) >= since)) continue;
    const read = u.cache_read_input_tokens ?? u.cacheRead ?? 0;
    const fresh = (u.input_tokens ?? u.input ?? 0) + (u.cache_creation_input_tokens ?? u.cacheWrite ?? 0);
    if (read + fresh === 0) continue;
    answers.set(message.id ?? message.responseId ?? `${entry.timestamp} ${read}`, { model: message.model, read, fresh, out: u.output_tokens ?? u.output ?? 0 });
    sessions.add(file);
  }
}
const sum = (list, key) => list.reduce((total, one) => total + one[key], 0);
const all = [...answers.values()], tokens = sum(all, "read") + sum(all, "fresh") + sum(all, "out");

// ---- stories: done now and not at the start
const done = (text) => { try { return new Set(JSON.parse(text).milestones.flatMap(({ stories }) => stories.filter(({ status }) => status === "done").map(({ id }) => id))); } catch { return new Set(); } };
const commit = git("rev-list", "-1", `--before=${Math.floor(since / 1000)}`, "HEAD"), before = done(commit && git("show", `${commit}:work/progress.json`));
const stories = [...done(readFileSync("work/progress.json", "utf8"))].filter((id) => !before.has(id));

// ---- GitHub
const json = (...args) => { try { return JSON.parse(run("gh", ...args)); } catch { return []; } };
const time = (a, b) => (Date.parse(b) - Date.parse(a)) / 60_000;
const median = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const day = new Date(since).toISOString().slice(0, 10);
const runs = json("run", "list", "--workflow", "ci", "--created", `>=${day}`, "--limit", "500", "--json", "databaseId,conclusion,status,createdAt,startedAt,updatedAt")
  .filter((one) => Date.parse(one.createdAt) >= since && ["success", "failure"].includes(one.conclusion));
const passed = runs.filter(({ conclusion }) => conclusion === "success");
const slowest = runs[0] ? (json("run", "view", String(runs[0].databaseId), "--json", "jobs").jobs ?? [])
  .map((job) => ({ name: job.name, minutes: time(job.startedAt, job.completedAt) })).sort((a, b) => b.minutes - a.minutes).slice(0, 4) : [];
const merged = json("pr", "list", "--state", "merged", "--search", `merged:>=${day}`, "--limit", "500", "--json", "createdAt,mergedAt,labels");
const escaped = json("issue", "list", "--state", "all", "--label", "escaped", "--search", `created:>=${day}`, "--json", "number").length;

// ---- say it
const big = (n) => (n >= 1e9 ? `${(n / 1e9).toFixed(1)}B` : n >= 1e6 ? `${Math.round(n / 1e6)}M` : `${Math.round(n / 1e3)}k`);
const minutes = (n) => (n === undefined ? "-" : n >= 120 ? `${(n / 60).toFixed(1)} h` : `${Math.round(n)} min`);
const row = {
  "Stories done": stories.length,
  "CI, median": minutes(median(runs.map((one) => time(one.startedAt ?? one.createdAt, one.updatedAt)))),
  "CI passed": `${passed.length} of ${runs.length}`,
  Tokens: big(tokens),
  "Tokens per story": stories.length ? big(tokens / stories.length) : "-",
  "Context per call": all.length ? big((sum(all, "read") + sum(all, "fresh")) / all.length) : "-",
  "Pull request open": minutes(median(merged.map((one) => time(one.createdAt, one.mergedAt)))),
  Escaped: escaped,
};
console.log(`Since ${from}, ${new Date(since).toISOString().slice(0, 16).replace("T", " ")} UTC\n`);
for (const [what, value] of Object.entries(row)) console.log(`${what.padEnd(20)}${value}`);
console.log(`\nModels, over ${sessions.size} sessions`);
for (const [model, list] of Object.entries(Object.groupBy(all, ({ model }) => model)).sort(([, a], [, b]) => sum(b, "read") - sum(a, "read"))) {
  console.log(`  ${model.padEnd(20)}${String(list.length).padStart(7)} calls  read again ${big(sum(list, "read"))}, new ${big(sum(list, "fresh"))}, written ${big(sum(list, "out"))}`);
}
if (slowest.length) console.log(`\nSlowest jobs of the last run: ${slowest.map((one) => `${one.name} ${minutes(one.minutes)}`).join(", ")}`);
if (name) {
  appendFileSync("work/loop.md", `| ${[name, ...Object.values(row)].join(" | ")} |  |\n`);
  console.log("\nAdded to work/loop.md. Fill in its last column: the one thing that changes now.");
}
