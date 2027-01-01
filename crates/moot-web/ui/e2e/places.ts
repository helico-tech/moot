import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { FullConfig, FullResult, Reporter, Suite, TestCase, TestResult } from "@playwright/test/reporter";
import { type Place, PLACES } from "../src/api/places";
import { type Called, CALLED, OPERATIONS } from "./called";

/** What leaves no test out. With any other word behind `just e2e`, a file or a filter, only a part runs. Of `--shard=1/4` the other machines run the rest. */
const WHOLE = /^--(project|workers|reporter|trace|headed|output|shard=)/;
/** Where each shard leaves what its pages asked for, and `whole.mjs` finds it: `native-1-of-4.json`. */
export const SHARDS = path.resolve(import.meta.dirname, "../../../../target/calls");
const say = (wrong: string[]) => `\nThe web app and the table differ, ${wrong.length === 1 ? "in 1 thing" : `in ${wrong.length} things`}. docs/design/testing.md, section 4.1, says what this is.\n${wrong.map((line) => `- ${line}`).join("\n")}`;

/** What is wrong when all shards are put together: one that is not there counts as wrong. */
export function together(files: { name: string; calls: Called[] }[], hosts: string[]) {
  return hosts.flatMap((host) => {
    const own = files.flatMap(({ name, calls }) => {
      const [, of, number, total] = /^(\w+)-(\d+)-of-(\d+)\.json$/.exec(name) ?? [];
      return of === host ? [{ number: Number(number), total: Number(total), calls }] : [];
    });
    const total = own[0]?.total ?? 1, numbers = new Set(own.map(({ number }) => number));
    if (own.some((one) => one.total !== total) || numbers.size !== total) return [`${host}: ${numbers.size} of ${total} shards told what they called.`];
    return missing(own.flatMap(({ calls }) => calls)).map((line) => `${host}: ${line}`);
  });
}
export const report = (files: Parameters<typeof together>[0], hosts: string[]) => { const wrong = together(files, hosts); return wrong.length ? say(wrong) : ""; };
const runsAll = () => process.argv.slice(process.argv.indexOf("test") + 1).every((word) => WHOLE.test(word));

const fits = (at: string, on: string) => new RegExp(`^${at.replace(/:\w+/g, "[^/]+")}$`).test(on);

/** What a page asked for that moot does not have. */
export const unknown = (calls: Called[], known = OPERATIONS) => [...new Set(calls.flatMap(({ what, on, fields }) => {
  if (what.includes(" ")) return []; // a route
  const has = known.get(what);
  if (!has) return [`${what} was called on ${on}, and moot has no such operation.`];
  return fields.filter((name) => !(name in has)).map((name) => `${what} was called on ${on} with ${name}, which it does not have.`);
}))];

/** Which rows no page called from their place, and which fields no page sent. */
export function missing(calls: Called[], places: Record<string, Place> = PLACES, known = OPERATIONS) {
  return Object.entries(places).flatMap(([row, { at, press, by, without = [] }]) => {
    const what = by ?? row, sent = new Set(calls.filter((one) => one.what === row).flatMap(({ fields }) => fields));
    const never = !calls.some((one) => one.what === what && fits(at, one.on));
    return [
      ...(never ? [`${row} was never called on ${at}.${by ? ` It comes with ${by}.` : ""}${press ? ` One presses “${press}” there.` : ""}`] : []),
      ...(by ? [] : Object.keys(known.get(row) ?? {}).filter((name) => !sent.has(name) && !(without as string[]).includes(name)).map((name) => `${row} was never called with ${name}.`)),
    ];
  });
}

/** At the end of `just e2e`: whether everything that moot can do was done in the web app, at the place that `src/api/places.ts` says. docs/design/testing.md, section 4.1. */
export default class Everywhere implements Reporter {
  #calls: Called[] = [];
  #is = false;
  #shard: FullConfig["shard"] = null;

  onBegin({ shard }: FullConfig, suite: Suite) { this.#shard = shard; this.#is = suite.suites.some(({ title }) => title === "chromium" || (shard && title === "webkit")); }

  onTestEnd(_: TestCase, { attachments }: TestResult) {
    const body = attachments.find(({ name }) => name === CALLED)?.body;
    if (body) this.#calls.push(...(JSON.parse(body.toString()) as Called[]));
  }

  async onEnd({ status }: FullResult) {
    if (!this.#is) return;
    // A test that failed did not come to its end, and one that did not run called nothing.
    const whole = status === "passed" && runsAll();
    const wrong = [...unknown(this.#calls), ...(whole && !this.#shard ? missing(this.#calls) : [])];
    if (whole && this.#shard) {
      const { current, total } = this.#shard, host = process.env.MOOT_E2E_WORKER ? "worker" : "native";
      mkdirSync(SHARDS, { recursive: true });
      writeFileSync(path.join(SHARDS, `${host}-${current}-of-${total}.json`), JSON.stringify(this.#calls));
    }
    if (wrong.length === 0) return;
    console.log(say(wrong));
    return { status: "failed" as const };
  }
}
