import { test as base, expect } from "@playwright/test";
import { OWNER, Person } from "./person";
import { Server, type Serve } from "./server";
import { Watch } from "./watch";

/** `setup()` names the workspace "Test" and gives its owner, Mia, in `#general`. */
export type TestServer = Server & { setup: () => Promise<Person> };

type Fixtures = {
  /** Which server the test gets: `test.use({ serve: { env: { MOOT_TEST_NOW: "1773325800000" } } })`. */
  serve: Serve;
  /** A `moot serve` of the test's own. */
  server: TestServer;
  watch: Watch;
  /** Allows the faults that match, in a test of failure. */
  expectErrors: (...patterns: RegExp[]) => void;
};

export const test = base.extend<Fixtures>({
  serve: [{}, { option: true }],

  server: async ({ serve, browser }, use, info) => {
    const server = await Server.start(serve), people: Person[] = [];
    const setup = async () => {
      const token = new URL(await server.setupLink).hash.slice(1);
      const answer = await fetch(`${server.url}/api/v1/setup.complete`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ token, workspace_name: "Test", name: "Mia Larsen", ...OWNER }),
      });
      if (!answer.ok) throw new Error(`setup: ${await answer.text()}`);
      const mia = new Person(browser, server, OWNER);
      people.push(mia);
      return mia;
    };
    let well = false;
    try {
      await use(Object.assign(server, { setup }));
      for (const { handle, watch } of people) expect(watch.take(), `what went wrong in the browser of ${handle}`).toEqual([]);
      well = info.status === info.expectedStatus;
    } finally {
      if (!well) await info.attach("server.log", { body: server.log(), contentType: "text/plain" });
      for (const person of people) await person.close();
      await server.remove();
    }
  },

  // `page.goto("/c/1")` is a page of the test's server.
  baseURL: ({ server }, use) => use(server.url),

  // It asks for the server so that it ends first: a fault it finds then still gets the server's log.
  watch: async ({ server: _ }, use) => {
    const watch = new Watch();
    await use(watch);
    expect(watch.take(), "what went wrong in the browser").toEqual([]);
  },

  context: async ({ context, watch }, use) => {
    watch.listen(context);
    await use(context);
  },

  expectErrors: ({ watch }, use) => use((...patterns) => watch.allow(...patterns)),
});

export { expect };
