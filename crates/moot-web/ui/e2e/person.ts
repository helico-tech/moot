import type { Browser, BrowserContext, Page } from "@playwright/test";
import { type Input, type Op, type Output, pathOf } from "../src/api/client";
import type { Passkey } from "./passkey";
import type { Server } from "./server";
import { follow, trailOf } from "./trail";
import { Watch } from "./watch";

export const SIZES = {
  desktop: { viewport: { width: 1440, height: 900 } },
  phone: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true },
};
export type Size = keyof typeof SIZES;

/** Without a passkey it is somebody of the demo team: they need none. */
export type Who = { handle: string; passkey?: Passkey };
/** The owner of the demo team. */
export const SANNE: Who = { handle: "sanne" };
/** One of its members, who runs nothing. */
export const PRIYA: Who = { handle: "priya" };
/** Another one. */
export const DAAN: Who = { handle: "daan" };
/** She is only in the other workspace of the demo, the rowing club. */
export const VERA: Who = { handle: "vera" };
/** She was in it once, and is in no workspace now. */
export const NOOR: Who = { handle: "noor" };

/** In a page: whatever is there of passkeys gives way to what moot looks for. */
export function passkeysAsInSafari() {
  Object.defineProperty(window, "PublicKeyCredential", { configurable: true, writable: true, value: { parseCreationOptionsFromJSON() {} } });
}

/**
 * Safari has passkeys. Playwright's WebKit on Linux has none, and Playwright puts a class of its own there (`_publicKeyCredentialScript`
 * in its coreBundle.js, 1.66.1), before any script of ours and without `parseCreationOptionsFromJSON`. moot would show "This browser
 * can’t use passkeys" in place of its pages. No test tagged @webkit uses a passkey. This can go when that class has the function.
 */
export async function likeSafari(context: BrowserContext) {
  if (context.browser()?.browserType().name() === "webkit") await context.addInitScript(passkeysAsInSafari);
}

/** From here on `page.goto("/c/1")` is a page of the workspace, in every page of this browser. */
export function atHome(context: BrowserContext, server: Server) {
  context.on("page", (page) => {
    const goto = page.goto.bind(page);
    page.goto = (path, options) => goto(server.at(path), options);
  });
  return context;
}

/** Signs somebody in with these calls to the server: with their passkey, or as one of the demo team. */
async function letIn<A>({ handle, passkey }: Who, server: Server, post: (op: Op, input: unknown) => Promise<A>, read: (answer: A) => Promise<unknown>) {
  passkey ??= server.teamKeys.get(handle);
  if (!passkey) return post("auth.demo", { handle });
  return post("auth.finish", passkey.show((await read(await post("auth.start", {}))) as Output<"auth.start">, server.url));
}

/** Signs this browser in, over the API. */
export async function signIn(context: BrowserContext, server: Server, who = SANNE) {
  await letIn(who, server, async (op, data) => {
    const answer = await context.request.post(`${server.url}/api/v1/${op}`, { data, headers: { origin: server.url } });
    if (!answer.ok()) throw new Error(`${who.handle} cannot sign in: ${await answer.text()}`);
    return answer;
  }, (answer) => answer.json());
}

/** What destroys something wants to hear that somebody means it. */
type Asks = { [O in Op]: string extends keyof Input<O> ? never : "sure" extends keyof Input<O> ? O : never }[Op];
const ASKS: Record<Asks, true> = {
  "message.delete": true, "file.delete": true, "channel.archive": true, "channel.leave": true, "channel.add_member": true, "channel.remove_member": true,
  "user.deactivate": true, "token.revoke": true, "account.revoke_token": true, "invite.revoke": true, "webhook.delete": true,
};

/** Calls operations as this person, without a browser, and means what they do. `cookie`: the session that they have. */
export function callerOf(server: Server, who: Who, cookie?: string, workspace = server.workspace) {
  const { url } = server;
  const post = async (op: Op, input: unknown, cookie = "") => {
    const address = url + pathOf(op, workspace);
    const init = { method: "POST", headers: { "content-type": "application/json", origin: url, cookie }, body: JSON.stringify(input) };
    const answer = await (server.worker ? server.worker.post(address, init) : fetch(address, init));
    if (!answer.ok) throw Object.assign(new Error(), { answer: await answer.text(), op });
    return answer;
  };
  const enter = () => letIn(who, server, post, (answer) => answer.json()).then(cookieOf);
  let mine = cookie === undefined ? undefined : Promise.resolve(cookie);
  return async <O extends Op>(op: O, input: Input<O>): Promise<Output<O>> => {
    const ask = async () => post(op, op in ASKS ? { sure: true, ...input } : input, await (mine ??= enter()));
    const answer = await ask().catch((error: { answer?: string }) => {
      // Ten minutes later, by the clock of the test: they show their passkey again, as a person does.
      if (!who.passkey || !error.answer?.includes('"prove":"passkey"')) throw error;
      mine = enter();
      return ask();
    }).catch((error: Error & { answer?: string; op?: Op }) => {
      if (error.answer) error.message = `${error.op} as ${who.handle}: ${error.answer}`;
      throw error;
    });
    return (await answer.json()) as Output<O>;
  };
}

/** The session that this answer opened. */
export const cookieOf = (answer: Response) => answer.headers.getSetCookie()[0]!.split(";")[0]!;

/** Somebody on a server, with browsers of their own. */
export class Person implements Who {
  readonly handle: string;
  readonly passkey?: Passkey;
  /** What goes wrong in their browsers. */
  readonly watch = new Watch();
  #server: Server;
  #browser?: Browser;
  #cookie?: string;
  #devices = new Map<Size, Promise<BrowserContext>>();
  /** Calls an operation as this person, without a browser. */
  readonly api: ReturnType<typeof callerOf>;

  /** The same in another workspace: `sanne.in("/other")("message.send", …)`. */
  in(workspace: string) { return callerOf(this.#server, this, this.#cookie, workspace); }

  constructor(browser: Browser | undefined, server: Server, who: Who, cookie?: string) {
    this.handle = who.handle;
    this.passkey = who.passkey;
    this.#server = server;
    this.#browser = browser;
    this.#cookie = cookie;
    this.api = callerOf(server, who, cookie);
  }

  /** Puts a file on the server, for `files` of `message.send`. `query`: `width=1600&height=900` of a picture. */
  async upload(name: string, type: string, body: string | Uint8Array<ArrayBuffer>, query = ""): Promise<Output<"file.show">> {
    if (!this.#cookie) throw new Error(`${this.handle} has no session to upload with`);
    const { url, workspace } = this.#server;
    const answer = await fetch(`${url}${workspace}/api/v1/files?name=${encodeURIComponent(name)}&${query}`, { method: "POST", headers: { "content-type": type, origin: url, cookie: this.#cookie }, body });
    if (!answer.ok) throw new Error(`upload as ${this.handle}: ${await answer.text()}`);
    return (await answer.json()) as Output<"file.show">;
  }

  /** A page of their own, signed in. A second one is another tab of the same browser; a phone is another device. */
  async open(path = "/", { size = "desktop", live = false }: { size?: Size; /** Wait for its first event too: a page is there before its stream is. */ live?: boolean } = {}): Promise<Page> {
    if (!this.#devices.has(size)) this.#devices.set(size, this.#device(size));
    const page = await (await this.#devices.get(size)!).newPage();
    const event = live && page.waitForEvent("websocket").then((stream) => stream.waitForEvent("framereceived"));
    await page.goto(path);
    await event;
    return page;
  }

  async #device(size: Size) {
    const context = atHome(await this.#browser!.newContext({ ...SIZES[size], baseURL: this.#server.url }), this.#server);
    this.watch.listen(context);
    await likeSafari(context);
    await follow(context);
    await signIn(context, this.#server, this);
    return context;
  }

  /** Allows the faults that match in their browsers, in a test of failure. */
  expectErrors(...patterns: RegExp[]) { this.watch.allow(...patterns); }

  /** Of each page that is open, for who reads why a test failed. */
  async trails() {
    const pages = (await Promise.all(this.#devices.values())).flatMap((context) => context.pages());
    return Promise.all(pages.map(trailOf));
  }

  async close() {
    for (const context of this.#devices.values()) await (await context).close();
  }
}
