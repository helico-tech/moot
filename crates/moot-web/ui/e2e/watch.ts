import type { BrowserContext } from "@playwright/test";
import { noteCalls } from "./called";

/** Hears everything that goes wrong in a browser. Whatever is left at the end fails the test. */
export class Watch {
  #heard: string[] = [];
  // WebKit on Linux calls it an error that it does not know this part of the viewport line in index.html. It is for Chromium.
  // On the Worker a page whose session or place is over hears `reset` before the close (docs/design/contract.md), and asks what it still may.
  #allowed = [/^error: Viewport argument key "interactive-widget" not recognized and ignored\./,
    ...(process.env.MOOT_E2E_WORKER ? [/^error: .* 40[14]\b.*\/api\/v1\/(client\.boot|account\.show)\)$/] : [])];

  /** Every page of this context, the ones that open later too. A page that breaks our policy says so on the console. */
  listen(context: BrowserContext) {
    noteCalls(context);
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
