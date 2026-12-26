import type { Browser, BrowserContext, Page } from "@playwright/test";
import { type Input, type Op, type Output, pathOf } from "../src/api/client";
import type { Server } from "./server";
import { Watch } from "./watch";

export const SIZES = {
  desktop: { viewport: { width: 1440, height: 900 } },
  phone: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true },
};
export type Size = keyof typeof SIZES;

export type Who = { handle: string; password: string };
/** The owner of the demo team. */
export const MIA: Who = { handle: "mia", password: "demo-team" };
/** One of its members, who runs nothing. */
export const PRIYA: Who = { handle: "priya", password: "demo-team" };
/** Another one. */
export const TOM: Who = { handle: "tom", password: "demo-team" };
/** She was in it once, and is in no workspace now. */
export const NOOR: Who = { handle: "noor", password: "demo-team" };
/** The one of a server that `server.setup()` has set up. */
export const OWNER: Who = { handle: "mia", password: "a password for tests" };

/** From here on `page.goto("/c/1")` is a page of the workspace, in every page of this browser. */
export function atHome(context: BrowserContext, server: Server) {
  context.on("page", (page) => {
    const goto = page.goto.bind(page);
    page.goto = (path, options) => goto(server.at(path), options);
  });
  return context;
}

/** Signs this browser in, over the API. */
export async function signIn(context: BrowserContext, server: Server, who = MIA) {
  const answer = await context.request.post(`${server.url}/api/v1/auth.login`, { data: who, headers: { origin: server.url } });
  if (!answer.ok()) throw new Error(`${who.handle} cannot sign in: ${await answer.text()}`);
}

/** Calls operations as this person, without a browser. */
export function callerOf(server: Server, who: Who, workspace = server.workspace) {
  const { url } = server;
  const post = async (op: Op, input: unknown, cookie = "") => {
    const answer = await fetch(url + pathOf(op, workspace), { method: "POST", headers: { "content-type": "application/json", origin: url, cookie }, body: JSON.stringify(input) });
    if (!answer.ok) throw new Error(`${op} as ${who.handle}: ${await answer.text()}`);
    return answer;
  };
  let cookie: Promise<string> | undefined;
  return async <O extends Op>(op: O, input: Input<O>): Promise<Output<O>> => {
    cookie ??= post("auth.login", who).then((answer) => answer.headers.getSetCookie()[0]!.split(";")[0]!);
    const answer = await post(op, input, await cookie);
    return (await answer.json()) as Output<O>;
  };
}

/** Somebody on a server, with browsers of their own. */
export class Person {
  readonly handle: string;
  /** What goes wrong in their browsers. */
  readonly watch = new Watch();
  #who: Who;
  #server: Server;
  #browser: Browser;
  #devices = new Map<Size, Promise<BrowserContext>>();
  /** Calls an operation as this person, without a browser. */
  readonly api: ReturnType<typeof callerOf>;

  /** The same in another workspace: `mia.in("/other")("message.send", …)`. */
  in(workspace: string) { return callerOf(this.#server, this.#who, workspace); }

  constructor(browser: Browser, server: Server, who: Who) {
    this.handle = who.handle;
    this.#who = who;
    this.#server = server;
    this.#browser = browser;
    this.api = callerOf(server, who);
  }

  /** A page of their own, signed in. A second one is another tab of the same browser; a phone is another device. */
  async open(path = "/", { size = "desktop" }: { size?: Size } = {}): Promise<Page> {
    if (!this.#devices.has(size)) this.#devices.set(size, this.#device(size));
    const page = await (await this.#devices.get(size)!).newPage();
    await page.goto(path);
    return page;
  }

  async #device(size: Size) {
    const context = atHome(await this.#browser.newContext({ ...SIZES[size], baseURL: this.#server.url }), this.#server);
    this.watch.listen(context);
    await signIn(context, this.#server, this.#who);
    return context;
  }

  /** Allows the faults that match in their browsers, in a test of failure. */
  expectErrors(...patterns: RegExp[]) { this.watch.allow(...patterns); }

  async close() {
    for (const context of this.#devices.values()) await (await context).close();
  }
}
