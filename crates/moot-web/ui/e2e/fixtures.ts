import { test as base, expect } from "@playwright/test";
import { atHome, OWNER, Person, type Who } from "./person";
import { pathOf } from "../src/api/client";
import { Server, type Serve } from "./server";
import { Watch } from "./watch";

export type TestServer = Server & {
  /** Makes the workspace "Test", at `/test`, and gives its owner, Mia, in `#general`. */
  setup: () => Promise<Person>;
  /** Somebody new in `#general`, whom Mia has invited: `join("ben", "Ben Okafor")`. After `setup`. Or in the `#general` of another workspace of hers alone: `/other`. */
  join: (handle: string, name: string, workspace?: string) => Promise<Person>;
};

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
    /** Makes an account with the token of this link. */
    const enter = async (op: "setup.complete" | "invite.accept", link: string, who: Who, more: object, workspace = server.workspace) => {
      const answer = await fetch(server.url + pathOf(op, workspace), {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ token: new URL(link).hash.slice(1), ...who, ...more }),
      });
      if (!answer.ok) throw new Error(`${op}: ${await answer.text()}`);
      const person = new Person(browser, server, who);
      people.push(person);
      return person;
    };
    const setup = async () => enter("setup.complete", await server.setupLink, OWNER, { workspace_name: "Test", workspace_address: "test", name: "Mia Larsen" });
    const join = async (handle: string, name: string, workspace = server.workspace) => {
      const [mia] = people;
      if (!mia) throw new Error("join: nobody has set it up");
      const { url } = await mia.in(workspace)("invite.create", { max_uses: 1 });
      return enter("invite.accept", url, { handle, password: OWNER.password }, { name }, workspace);
    };
    let well = false;
    try {
      await use(Object.assign(server, { setup, join }));
      for (const { handle, watch } of people) expect(watch.take(), `what went wrong in the browser of ${handle}`).toEqual([]);
      well = info.status === info.expectedStatus;
    } finally {
      if (!well) await info.attach("server.log", { body: server.log(), contentType: "text/plain" });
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
    await use(context);
  },

  expectErrors: ({ watch }, use) => use((...patterns) => watch.allow(...patterns)),
});

export { expect };
