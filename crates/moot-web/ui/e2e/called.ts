import { readFileSync } from "node:fs";
import path from "node:path";
import type { BrowserContext, Page, Request } from "@playwright/test";
import { baseOf } from "../src/lib/address";

/* What the pages of a test ask the server for: docs/design/testing.md, section 4.1, "Everything is in the web app". */

/** The attachment in which a test hands it to the reporter `places.ts`. */
export const CALLED = "called";
/** An operation or a route, `workspace.delete` or `GET /files`, the page that asked for it, `/server/workspaces`, and what was in it. */
export type Called = { what: string; on: string; fields: string[] };

type Field = { default?: unknown };
type Schema = { $ref?: string; properties?: Record<string, Field> };
type Document = { paths: Record<string, { post?: { operationId?: string; requestBody: { content: Record<string, { schema: Schema }> } } }>; components: { schemas: Record<string, Schema> } };

/** Each operation and each step that moot has, with its fields. */
export const OPERATIONS = (() => {
  const { paths, components } = JSON.parse(readFileSync(path.resolve(import.meta.dirname, "../../../../docs/openapi.json"), "utf8")) as Document;
  return new Map(Object.values(paths).flatMap(({ post }) => {
    if (!post?.operationId) return []; // a way that is no operation, such as the bytes of a file
    const { schema } = post.requestBody.content["application/json"]!, name = schema.$ref?.split("/").at(-1);
    return [[post.operationId, (name ? components.schemas[name]! : schema).properties ?? {}] as const];
  }));
})();

/** The part of an address that the routes of the app know: without its workspace. What a workspace has at `/` is not what the server has there. */
function pageOf(url: string) {
  const { pathname } = new URL(url), base = baseOf(pathname), rest = pathname.slice(base.length);
  return rest === "" || (rest === "/" && base) ? pathname : rest;
}

/** What this address is, when it is one of moot that a page can ask: `[^/]+` is the workspace. */
function named(method: string, url: string) {
  const { pathname } = new URL(url), [, op] = /^(?:\/[^/]+)?\/api\/v1\/([^/]+)$/.exec(pathname) ?? [];
  if (op) return op === "files" || op === "events" ? `${method} /${op}` : op;
  return /^\/[^/]+\/files\//.test(pathname) ? `${method} /files` : undefined;
}

/** What is in it. A field that is null, or what it is when one leaves it out, says nothing. */
function fieldsOf(op: string, request: Request) {
  const known = OPERATIONS.get(op);
  const input = known && (request.postDataJSON() as Record<string, unknown> | null);
  return Object.entries(input ?? {}).filter(([name, value]) => value !== null && JSON.stringify(value) !== JSON.stringify(known![name]?.default)).map(([name]) => name);
}

const heard = new Map<string, Called>();
const note = (one: Called) => { heard.set(JSON.stringify(one), one); };

/** Notes it for every page of this context. */
export function noteCalls(context: BrowserContext) {
  context.on("request", (request) => {
    const what = named(request.method(), request.url());
    if (!what) return;
    let url: string;
    try { url = request.frame().url(); } catch { return; } // a page that is opened at the address itself: no page of moot asks there
    if (url.startsWith("http")) note({ what, on: pageOf(url), fields: fieldsOf(what, request) });
  });
  context.on("page", (page: Page) => page.on("websocket", (socket) => {
    const what = named("GET", socket.url().replace(/^ws/, "http"));
    if (what) note({ what, on: pageOf(page.url()), fields: [] });
  }));
}

/** What was noted since the last time. A worker runs one test at a time. */
export function takeCalls() {
  const all = [...heard.values()];
  heard.clear();
  return all;
}
