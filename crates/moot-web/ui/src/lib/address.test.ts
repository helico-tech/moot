import { afterEach, expect, test, vi } from "vitest";
import { base, within } from "./address";

afterEach(() => vi.unstubAllGlobals());
const at = (pathname: string) => vi.stubGlobal("location", { pathname });

test("the first part of the address is the workspace, but on the server's own pages", () => {
  for (const [path, is] of [["/test", "/test"], ["/test/", "/test"], ["/harbour-bikes/c/7", "/harbour-bikes"], ["/Test/c/7", "/test"], ["/logins", "/logins"]] as const) { at(path); expect(base(), path).toBe(is); }
  for (const path of ["/", "/login", "/setup", "/link", "/server/people", "/kit/controls", "//evil.example/c/1"]) { at(path); expect(base(), path).toBe(""); }
});

test("a path is in the workspace only behind the whole of its address", () => {
  at("/test/c/1");
  expect(["/test", "/test/", "/test/c/7", "/Test/c/7"].map(within)).toEqual(["/", "/", "/c/7", "/c/7"]);
  expect(["/", "/c/7", "/tests/c/7", "/other/test/c/7", "/login"].map(within)).toEqual([undefined, undefined, undefined, undefined, undefined]);
  at("/login");
  expect(["/login", "/", "/test"].map(within)).toEqual([undefined, undefined, undefined]);
});
