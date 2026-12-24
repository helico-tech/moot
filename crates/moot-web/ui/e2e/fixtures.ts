import { test as base, expect, type BrowserContext } from "@playwright/test";
import { Server, type Serve } from "./server";

/** Hears everything that goes wrong in a browser. Whatever is left at the end fails the test. */
export class Watch {
  #heard: string[] = [];
  // WebKit on Linux calls it an error that it does not know this part of the viewport line in index.html. It is for Chromium.
  #allowed = [/^error: Viewport argument key "interactive-widget" not recognized and ignored\./];

  /** Every page of this context, the ones that open later too. A page that breaks our policy says so on the console. */
  listen(context: BrowserContext) {
    context.on("console", (message) => {
      if (message.type() === "error") this.#heard.push(`error: ${message.text()} (${message.location().url})`);
    });
    context.on("weberror", (e) => this.#heard.push(`uncaught: ${e.error()}`));
    context.on("response", (response) => {
      if (response.status() >= 500) this.#heard.push(`${response.status()}: ${response.url()}`);
    });
    context.on("requestfailed", (request) => {
      // A page that is left, and a query that nobody waits for any more, stop their requests on purpose.
      const why = request.failure()?.errorText ?? "";
      if (!/abort|cancel/i.test(why)) this.#heard.push(`failed: ${request.url()} (${why})`);
    });
  }

  /** From here on, and for what came before: a fault that matches is part of the test. */
  allow(...patterns: RegExp[]) { this.#allowed.push(...patterns); }

  /** What was heard and is not allowed. It is forgotten after this. */
  take() {
    const heard = this.#heard.filter((line) => !this.#allowed.some((pattern) => pattern.test(line)));
    this.#heard = [];
    return heard;
  }
}

type Fixtures = {
  /** Which server the test gets: `test.use({ serve: { env: { MOOT_TEST_NOW: "1773325800000" } } })`. */
  serve: Serve;
  /** A `moot serve` of the test's own. */
  server: Server;
  watch: Watch;
  /** Allows the faults that match, in a test of failure. */
  expectErrors: (...patterns: RegExp[]) => void;
};

export const test = base.extend<Fixtures>({
  serve: [{}, { option: true }],

  server: async ({ serve }, use, info) => {
    const server = await Server.start(serve);
    try {
      await use(server);
    } finally {
      if (info.status !== info.expectedStatus) await info.attach("server.log", { body: server.log(), contentType: "text/plain" });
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
