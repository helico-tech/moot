import { afterEach, expect, test, vi } from "vitest";
import { baseOf, isLocal, pathFor } from "./address";

afterEach(() => vi.unstubAllGlobals());
const at = (pathname: string) => vi.stubGlobal("location", { pathname });
/** A page that was loaded at this address. */
const load = (pathname: string) => { at(pathname); vi.resetModules(); return import("./address"); };

test("the first part of the address is the workspace, but on the server's own pages", () => {
  for (const [path, is] of [["/test", "/test"], ["/test/", "/test"], ["/harbour-bikes/c/7", "/harbour-bikes"], ["/Test/c/7", "/test"], ["/logins", "/logins"]] as const) expect(baseOf(path), path).toBe(is);
  for (const path of ["/", "/login", "/setup", "/link", "/account/allow", "/server/people", "/kit/controls", "//evil.example/c/1"]) expect(baseOf(path), path).toBe("");
});

test("a page stays in its workspace when the address goes to another one", async () => {
  const { base } = await load("/test/c/1");
  expect(base()).toBe("/test");
  at("/other/c/1");
  expect(base()).toBe("/test");
});

test("a path is in the workspace only behind the whole of its address", async () => {
  let { within } = await load("/test/c/1");
  expect(["/test", "/test/", "/test/c/7", "/Test/c/7"].map(within)).toEqual(["/", "/", "/c/7", "/c/7"]);
  expect(["/", "/c/7", "/tests/c/7", "/other/test/c/7", "/login"].map(within)).toEqual([undefined, undefined, undefined, undefined, undefined]);
  ({ within } = await load("/login"));
  expect(["/login", "/", "/test"].map(within)).toEqual([undefined, undefined, undefined]);
});

test("only what the server takes goes along to the login provider: contract.md, section 6", () => {
  for (const path of ["/", "/test/c/7?m=3", "/test/search?q=h%C3%A9", `/${"a".repeat(999)}`]) expect(pathFor(path), path).toBe(path);
  expect(pathFor("/test/c/7#message")).toBe("/test/c/7");
  for (const path of [undefined, "", "//evil.example", "test", "/a\\b", "/a b", "/é", `/${"a".repeat(1000)}`]) expect(pathFor(path), path).toBe("/");
});

test("a link to this computer is told from one that others can open", () => {
  for (const host of ["localhost", "127.0.0.1", "[::1]"]) {
    expect(isLocal(`http://${host}/invite#x`), host).toBe(true);
    expect(isLocal(`http://${host}:8484/invite#x`), `${host} with a port`).toBe(true);
  }
  for (const url of ["https://chat.example.com/invite#x", "http://192.168.1.5:8484/invite#x", "https://localhost.example.com/invite#x"]) {
    expect(isLocal(url), url).toBe(false);
  }
});
