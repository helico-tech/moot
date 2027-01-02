import { test as base, expect } from "@playwright/test";
import { CALLED, takeCalls } from "./called";
import { hosted, type TestServer } from "./host";
import { atHome, likeSafari } from "./person";
import type { Serve } from "./server";
import { follow, soon, trailOf } from "./trail";
import { Watch } from "./watch";

type Fixtures = {
  /** Which server the test gets: `test.use({ serve: { env: { MOOT_TEST_NOW: "1773325800000" } } })`. */
  serve: Serve;
  /** A server of the test's own. */
  server: TestServer;
  watch: Watch;
  /** Allows the faults that match, in a test of failure. */
  expectErrors: (...patterns: RegExp[]) => void;
  /** Hands what the pages asked for to `places.ts`. */
  calls: void;
};

export const test = base.extend<Fixtures, object>({
  // A Mac whose screen is locked draws the first picture of a new browser after 5 seconds, and until then nothing scrolls, loads
  // late or gets the focus. That wait is not of the first test.
  browser: [async ({ browser }, use) => {
    const page = await browser.newPage();
    await page.evaluate(() => new Promise((drawn) => requestAnimationFrame(drawn)));
    await page.close();
    await use(browser);
  }, { scope: "worker" }],

  serve: [{}, { option: true }],

  // Says where the focus was when a test failed, or where the page hangs. The Worker's tests keep no trace: a key could be in it.
  page: async ({ page }, use, info) => {
    // Chromium can stop a loop that never ends only when the debugger was on before. Two pictures hung once each, on GitHub.
    const cdp = info.project.name === "shots" ? await page.context().newCDPSession(page) : undefined;
    await cdp?.send("Debugger.enable");
    await follow(page);
    await use(page);
    if (info.status === info.expectedStatus) return;
    let found = await trailOf(page);
    if (!found && cdp) {
      const paused = new Promise<string>((done) => cdp.once("Debugger.paused", ({ callFrames }) => done(callFrames.map(({ functionName, url, location: { lineNumber, columnNumber } }) => `${functionName || "(no name)"} ${url.split("/").at(-1)}:${lineNumber + 1}:${(columnNumber ?? 0) + 1}`).join(" < "))));
      void cdp.send("Debugger.pause").catch(() => {});
      const stack = await soon(paused);
      void cdp.send("Debugger.resume").catch(() => {});
      found = stack ? `hangs in a script: ${stack}` : "hangs, but not in a script: in the browser itself";
    }
    info.annotations.push({ type: "focus", description: found ?? "the page is closed or hangs" });
  },

  // Around all others, so that it ends last.
  calls: [async ({}, use, info) => {
    takeCalls(); // of one that broke off
    await use();
    const calls = takeCalls();
    if (calls.length > 0) await info.attach(CALLED, { body: JSON.stringify(calls), contentType: "application/json" });
  }, { auto: true }],

  server: async ({ serve, browser }, use, info) => {
    const host = await hosted(serve, browser), { people } = host;
    let well = false;
    try {
      await use(host);
      for (const { handle, watch } of people) expect(watch.take(), `what went wrong in the browser of ${handle}`).toEqual([]);
      well = info.status === info.expectedStatus;
    } finally {
      if (!host.worker && !well) await info.attach("server.log", { body: host.log(), contentType: "text/plain" });
      if (!well) for (const person of people) for (const found of await person.trails()) info.annotations.push({ type: "focus", description: `${person.handle}: ${found ?? "the page hangs"}` });
      for (const person of people) await person.close();
      await host.remove();
    }
  },

  // `page.goto("/c/1")` is a page of the test's server, in its workspace: `atHome`.
  baseURL: ({ server }, use) => use(server.url),

  // It asks for the server so that it ends first: a fault it finds then still gets the server's log.
  watch: async ({ server: _ }, use) => {
    const watch = new Watch();
    await use(watch);
    expect(watch.take(), "what went wrong in the browser").toEqual([]);
  },

  context: async ({ context, server, watch }, use) => {
    atHome(context, server);
    watch.listen(context);
    await likeSafari(context);
    await use(context);
  },

  expectErrors: ({ watch }, use) => use((...patterns) => watch.allow(...patterns)),
});

/** The Worker checks boot and the account after a reset tells the page its session ended. */
export const SIGNED_OUT_ON_RESET = / 401\b.*\/api\/v1\/(client\.boot|account\.show)\)$/;

export type { TestServer } from "./host";
export { passkeys } from "./passkey";
export { expect };
