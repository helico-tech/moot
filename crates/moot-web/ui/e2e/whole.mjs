// After all shards of `just e2e` or `just e2e-cloudflare`: was everything that moot can do done in the web app?
// node e2e/whole.mjs native worker     docs/design/testing.md, section 4.1
import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { runnerImport } from "vite";

const hosts = process.argv.slice(2);
if (hosts.length === 0) throw Error("Usage: node e2e/whole.mjs native|worker ...");
const { module } = await runnerImport(path.resolve(import.meta.dirname, "places.ts"), { configFile: false, logLevel: "error" });
const names = existsSync(module.SHARDS) ? readdirSync(module.SHARDS) : [];
const wrong = module.report(names.map((name) => ({ name, calls: JSON.parse(readFileSync(path.join(module.SHARDS, name), "utf8")) })), hosts);
if (wrong) { console.error(wrong); process.exit(1); }
console.log(`Everything that moot can do was done in the web app: ${hosts.join(", ")}.`);
