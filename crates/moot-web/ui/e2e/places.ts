import type { FullConfig, FullResult, Reporter, Suite, TestCase, TestResult } from "@playwright/test/reporter";
import { type Place, PLACES } from "../src/api/places";
import { type Called, CALLED, OPERATIONS } from "./called";

/** What leaves no test out. With any other word behind `just e2e`, a file or a filter, only a part runs. */
const WHOLE = /^--(project|workers|reporter|trace|headed|output)\b/;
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

  onBegin(_: FullConfig, suite: Suite) { this.#is = suite.suites.some((project) => project.title === "chromium"); }

  onTestEnd(_: TestCase, { attachments }: TestResult) {
    const body = attachments.find(({ name }) => name === CALLED)?.body;
    if (body) this.#calls.push(...(JSON.parse(body.toString()) as Called[]));
  }

  async onEnd({ status }: FullResult) {
    if (!this.#is) return;
    // A test that failed did not come to its end, and one that did not run called nothing.
    const wrong = [...unknown(this.#calls), ...(status === "passed" && runsAll() ? missing(this.#calls) : [])];
    if (wrong.length === 0) return;
    console.log(`\nThe web app and the table differ, ${wrong.length === 1 ? "in 1 thing" : `in ${wrong.length} things`}. docs/design/testing.md, section 4.1, says what this is.\n${wrong.map((line) => `- ${line}`).join("\n")}`);
    return { status: "failed" as const };
  }
}
