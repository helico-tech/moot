import { readFileSync } from "node:fs";
import type { ReactElement } from "react";
import { createRoutesFromElements, type RouteObject } from "react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { baseOf } from "@/lib/address";
import { NEVER, type Place, PLACES, ROUTES } from "./places";

type Schema = { $ref?: string; properties?: Record<string, unknown> };
type Operation = { operationId: string; "x-step-of"?: string; requestBody: { content: Record<string, { schema: Schema }> } };
/** What has no `operationId` is a way that is no operation, such as the bytes of a file. */
type Document = { paths: Record<string, { get?: object; post?: Operation | Omit<Operation, "operationId"> }>; components: { schemas: Record<string, Schema> } };
const { paths, components } = JSON.parse(readFileSync(new URL("../../../../../docs/openapi.json", import.meta.url), "utf8")) as Document;
const operations = Object.values(paths).flatMap(({ post }) => (post && "operationId" in post ? post : []));
const steps = operations.filter((one) => one["x-step-of"]).map(({ operationId }) => operationId), rows = operations.map(({ operationId }) => operationId).filter((id) => !steps.includes(id));
/** The fields that this row takes. */
const fieldsOf = (row: string) => {
  const { schema } = operations.find(({ operationId }) => operationId === row)!.requestBody.content["application/json"]!, name = schema.$ref?.split("/").at(-1);
  return Object.keys((name ? components.schemas[name]! : schema).properties ?? {});
};
const places = Object.entries<Place>(PLACES);

/** Parts of the app want a window as soon as they are there. */
beforeAll(() => {
  const list = Object.assign(new EventTarget(), { matches: false });
  vi.stubGlobal("window", Object.assign(new EventTarget(), { matchMedia: () => list }));
  vi.stubGlobal("matchMedia", () => list);
  vi.stubGlobal("document", Object.assign(new EventTarget(), { documentElement: { dataset: {} }, hidden: false }));
});

/** Every address of these routes: those inside others whole. */
const all = (routes: RouteObject[], before = ""): string[] => routes.flatMap(({ path = "", children = [] }) => {
  const whole = path.startsWith("/") ? path : `${before}/${path}`.replace(/\/$/, "");
  return [...(path ? [whole] : []), ...all(children, path ? whole : before)];
});

test("every row has a place, and a step has none: they are what a page says to its browser", () => {
  expect(places.map(([row]) => row).sort()).toEqual(rows.sort());
  expect(steps.length).toBe(20);
});

test("each place is a route of the app, of the server or of a workspace", async () => {
  const { OfServer, OfWorkspace, pagePattern } = await import("@/app/routes"), of = (page: ReactElement<{ children?: React.ReactNode }>) => all(createRoutesFromElements(page.props.children));
  const ofServer = of(OfServer()), ofWorkspace = of(OfWorkspace());
  const page = components.schemas.ReportFailure!.properties!.page as { enum: string[] };
  expect(new Set(page.enum)).toEqual(new Set([...ofServer, ...ofWorkspace]));
  location.pathname = "/test/c/private-channel/u/42";
  expect(pagePattern()).toBe("/c/:channel/u/:user");
  location.pathname = "/test/files/42/private-file";
  expect(pagePattern()).toBe("/files/*");
  expect(places.filter(([, { at }]) => at.includes("*") || !(baseOf(at) ? ofWorkspace : ofServer).includes(at))).toEqual([]);
});

test("what comes in another way comes with a row, a step or a route", () => {
  const known = [...rows, ...steps, ...ROUTES], others = places.filter(([, { by }]) => by);
  expect(others.filter(([row, { by }]) => !known.includes(by!) || by === row)).toEqual([]);
  expect(others.map(([row]) => row).sort()).toEqual([
    "event.list", "file.download", "file.show", "file.upload", "message.show", "passkey.create", "provider.connect", "push.subscribe", "user.list", "user.show",
  ]);
});

test("the ways that are no operation are in the document, for a workspace", () => {
  const ways = Object.entries(paths).flatMap(([path, { get, post }]) => [...(get ? [`GET ${path}`] : []), ...(post && !("operationId" in post) ? [`POST ${path}`] : [])]);
  const at = (way: string) => way.replace(/ \/\{workspace\}(\/api\/v1)?(\/\w+).*/, " $2");
  expect(ROUTES.filter((route) => !ways.some((way) => way.includes("{workspace}") && at(way) === route))).toEqual([]);
});

test("only the pages of a list and the question of a program are left out, and only where they are", () => {
  for (const [row, { by, without = [] }] of places) {
    expect(without.filter((field) => !NEVER.includes(field) || !fieldsOf(row).includes(field)), row).toEqual([]);
    if (by) expect(without, `${row} has no fields to check`).toEqual([]);
  }
  expect([...NEVER].sort()).toEqual(["cursor", "limit", "question"]);
});
