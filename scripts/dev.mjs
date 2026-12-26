#!/usr/bin/env node
// `just dev`: the server with demo data and Vite side by side. A change in Rust builds the server and starts it
// again; a change in the web app is Vite's own work. Ctrl-C stops both, and when one ends the other does too.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { readdirSync, watch } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
process.env.MOOT_ADDR ??= "127.0.0.1:8585"; // never the port of an installed moot; Vite reads it too
process.env.MOOT_URL ??= "http://localhost:5173"; // where the browser is: Vite hands on what is for the server

/** Starts a program whose every line gets a name in front. */
function start(name, command, args, folder = root) {
  // In a process group of its own: then `stop` also reaches what it starts itself, such as npm's Vite.
  const child = spawn(command, args, { cwd: folder, detached: true, stdio: ["ignore", "pipe", "pipe"] });
  for (const stream of [child.stdout, child.stderr]) {
    createInterface({ input: stream }).on("line", (line) => console.log(`${name.padEnd(6)} | ${line}`));
  }
  child.on("error", (e) => console.log(`${name.padEnd(6)} | ${e.message}`));
  child.ended = new Promise((resolve) => { child.on("close", resolve); });
  return child;
}

async function stop(child) {
  if (child?.pid) {
    try { process.kill(-child.pid, "SIGTERM"); } catch { /* it has ended */ }
  }
  await child?.ended;
}

let server, web, builder, stopping = false;

async function end(code) {
  if (stopping) return;
  stopping = true;
  await Promise.all([server, web, builder].map(stop));
  process.exit(code);
}

function serve() {
  const child = (server = start("server", "cargo", ["run", "-p", "moot", "--", "serve", "--demo"]));
  child.ended.then(() => { if (child === server) end(1); });
}

let timer, building = false, again = false;

async function build() {
  if (building) { again = true; return; }
  building = true;
  let code;
  do {
    again = false;
    builder = start("server", "cargo", ["build", "-p", "moot"]);
    code = await builder.ended;
  } while (again && !stopping);
  if (code === 0 && !stopping) {
    const old = server;
    server = undefined; // its end is meant
    await stop(old);
    if (!stopping) serve();
  }
  building = false;
  if (again && !stopping) build(); // a change while the server started
}

function changed(_event, file) {
  if (!/\.(rs|toml|sql)$/.test(file ?? "")) return;
  clearTimeout(timer);
  timer = setTimeout(build, 200);
}

const { hostname, port } = new URL(`http://${process.env.MOOT_ADDR}`);
const probe = createServer().listen(Number(port || 80), hostname.replace(/^\[|\]$/g, ""));
try {
  await once(probe, "listening");
} catch (e) {
  console.error(`Cannot use ${process.env.MOOT_ADDR} (${e.code}). Take another port: MOOT_ADDR=127.0.0.1:8686 just dev`);
  process.exit(1);
}
await new Promise((resolve) => { probe.close(resolve); });

for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => end(0));
serve();
web = start("web", "npm", ["run", "dev"], join(root, "crates/moot-web/ui"));
web.ended.then(() => end(1));

watch(root, (event, file) => { if (file === "Cargo.toml") changed(event, file); });
for (const crate of readdirSync(join(root, "crates"), { withFileTypes: true })) {
  if (!crate.isDirectory()) continue;
  const folder = join(root, "crates", crate.name);
  // Not ui/: Vite watches it, and on Linux a watch takes a handle for each of the many files in node_modules.
  const web = crate.name === "moot-web";
  watch(folder, { recursive: !web }, changed);
  if (web) watch(join(folder, "src"), changed);
}
