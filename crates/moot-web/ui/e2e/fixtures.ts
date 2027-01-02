import { test as base, expect } from "@playwright/test";
import { type Op, type Output, pathOf } from "../src/api/client";
import { CALLED, takeCalls } from "./called";
import { Passkey } from "./passkey";
import { atHome, cookieOf, likeSafari, Person } from "./person";
import { Server, type Serve } from "./server";
import { Watch } from "./watch";
import { harbourBikes } from "./worker-team";

export type TestServer = Server & {
  /** Makes the workspace "Test", at `/test`, and gives its owner, Mia, in `#general`. */
  setup: () => Promise<Person>;
  /** Somebody new in `#general`, whom Mia has invited: `join("ben", "Ben Okafor")`. After `setup`. Or in the `#general` of another workspace, `/other`. */
  join: (handle: string, name: string, workspace?: string) => Promise<Person>;
};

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
    // The last keys with a name, and where the focus went. Never a letter: it could be of a key that somebody types.
    await page.addInitScript(() => {
      const trail: string[] = [], note = (what: string) => { trail.push(`${Math.round(performance.now())} ${what}`); if (trail.length > 12) trail.shift(); };
      const on = ({ target }: Event) => target instanceof HTMLElement ? target.dataset.slot ?? target.tagName : "page";
      Object.assign(window, { trail });
      window.addEventListener("keydown", (event) => { if (event.key.length > 1) note(`${event.key} on ${on(event)}, toasts: ${document.querySelectorAll("[data-slot=toast]").length}`); }, true);
      window.addEventListener("focusin", (event) => note(`focus to ${on(event)}`), true);
    });
    await use(page);
    if (info.status === info.expectedStatus) return;
    const soon = <T>(work: Promise<T>) => Promise.race([work, new Promise<undefined>((done) => setTimeout(done, 3000))]).catch(() => undefined);
    let found = await soon(page.evaluate(() => {
      const { tagName, dataset, role } = document.activeElement as HTMLElement;
      return `window ${document.hasFocus() ? "has" : "without"} focus, on ${[tagName, role, dataset.slot].filter(Boolean).join(" ")}; toasts: ${document.querySelectorAll("[data-slot=toast]").length}; before that: ${(window as Window & { trail?: string[] }).trail?.join(" | ")}`;
    }));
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
    const server = await Server.start(serve), people: Person[] = [];
    /** Makes an account with a setup or invite token and a passkey, and keeps the session that comes with it. */
    const enter = async (noun: "setup" | "invite", token: string, you: { handle: string; name: string }, more: object = {}, workspace = server.workspace) => {
      const post = async (op: Op, input: object) => {
        const answer = await fetch(server.url + pathOf(op, workspace), { method: "POST", headers: { "content-type": "application/json", origin: server.url }, body: JSON.stringify(input) });
        if (!answer.ok) throw new Error(`${op}: ${await answer.text()}`);
        return answer;
      };
      const start = await post(`${noun}.start`, { token, ...you, ...more });
      const { key: passkey, input } = Passkey.make((await start.json()) as Output<"passkey.start">, server.url);
      const person = new Person(browser, server, { handle: you.handle, passkey }, cookieOf(await post(`${noun}.finish`, input)));
      if (serve.kind === "team") server.teamKeys.set(you.handle, passkey);
      people.push(person);
      return person;
    };
    const setup = async () => enter("setup", await server.setupToken(), { handle: "mia", name: "Mia Larsen" },
      { workspace_name: serve.kind === "team" ? "Harbour Bikes" : "Test", workspace_address: server.workspace.slice(1) });
    const join = async (handle: string, name: string, workspace = server.workspace) => {
      const [mia] = people;
      if (!mia) throw new Error("join: nobody has set it up");
      const { url } = await mia.in(workspace)("invite.create", { max_uses: 1 });
      return enter("invite", new URL(url).hash.slice(1), { handle, name }, {}, workspace);
    };
    if (server.worker) server.link = async (account) => (await people[0]!.api("account.sign_in_link", { account })).url;
    let well = false;
    try {
      const host = Object.assign(server, { setup, join });
      if (server.worker && serve.kind === "team") await harbourBikes(host, serve.env?.MOOT_TEST_NOW);
      await use(host);
      for (const { handle, watch } of people) expect(watch.take(), `what went wrong in the browser of ${handle}`).toEqual([]);
      well = info.status === info.expectedStatus;
    } finally {
      if (!server.worker && !well) await info.attach("server.log", { body: server.log(), contentType: "text/plain" });
      for (const person of people) await person.close();
      await server.remove();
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

export { passkeys } from "./passkey";
export { expect };
