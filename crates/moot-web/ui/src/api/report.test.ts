import { afterEach, beforeEach, expect, test, vi } from "vitest";

const marker = "secret-from-the-message";
const sent = vi.fn<(url: string, init: RequestInit) => Promise<Response>>();
const body = (n: number) => JSON.parse(sent.mock.calls[n]![1].body as string);
const fail = (column: number) => {
  const error = new TypeError(`${marker}\n    at ${location.origin}/assets/${marker}.js:1:2`);
  error.stack = `${error.name}: ${error.message}\n    at render (${location.origin}/assets/index-example.js:1:${column})`;
  return error;
};

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal("window", new EventTarget());
  vi.spyOn(performance, "getEntriesByName").mockImplementation((file) => file === `${location.origin}/assets/index-example.js` ? [new PerformanceMark(file)] : []);
  vi.stubGlobal("fetch", sent.mockReset().mockResolvedValue(new Response("broken report answer")));
  const { watchFailures } = await import("./report");
  watchFailures(() => "/c/:channel", `${location.origin}/assets/index-example1.js?${marker}`);
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

test("only a pattern, known words and a place in our code leave the page", async () => {
  const { report, markOutdated } = await import("./report");
  const error = fail(22);
  error.name = marker;
  report("crash", error);
  expect(sent.mock.calls[0]![0]).toBe(`${location.origin}/api/v1/client.report`);
  expect(sent.mock.calls[0]![1]).toMatchObject({ referrer: "", mode: "cors", redirect: "error" });
  expect(body(0)).toEqual({ build: "/assets/index-example1.js", kind: "crash", page: "/c/:channel", error: "other", location: "/assets/index-example.js:1:22", version: "this" });
  markOutdated(true);
  report("uncaught", fail(23));
  expect(body(1)).toEqual({ build: "/assets/index-example1.js", kind: "uncaught", page: "/c/:channel", error: "TypeError", version: "older" });
  expect(JSON.stringify(sent.mock.calls)).not.toContain(marker);
});

test("a local moot can hear a crash even when the browser says it is offline", async () => {
  vi.stubGlobal("navigator", { onLine: false });
  const { report } = await import("./report");
  report("crash", fail(42));
  expect(sent).toHaveBeenCalledTimes(1);
  expect(body(0)).toMatchObject({ kind: "crash", location: "/assets/index-example.js:1:42" });
});

test("a made-up script and a number that is not one stay in the browser", async () => {
  const { report } = await import("./report");
  const error = new Error(marker);
  error.stack = `at ${location.origin}/assets/${marker}.js:1:2\nat https://elsewhere.example/assets/index-example.js:1:2`;
  report("answer", error, marker);
  expect(body(0)).toEqual({ build: "/assets/index-example1.js", kind: "answer", page: "/c/:channel", error: "Error", version: "this" });
});

test("a browser that puts off telling a size is no failure", () => {
  const ErrorEvent = class extends Event {
    message: string;
    error?: Error;
    constructor(message: string, error?: Error) { super("error"); this.message = message; this.error = error; }
  };
  vi.stubGlobal("ErrorEvent", ErrorEvent);
  window.dispatchEvent(new ErrorEvent("ResizeObserver loop completed with undelivered notifications."));
  expect(sent).not.toHaveBeenCalled();
  window.dispatchEvent(new ErrorEvent(marker, fail(7)));
  expect(body(0)).toMatchObject({ kind: "uncaught", location: "/assets/index-example.js:1:7" });
});

test("one per place, five per page, even when sending fails", async () => {
  const { report } = await import("./report");
  sent.mockRejectedValue(new TypeError("Failed to fetch"));
  const asset = fail(1);
  report("asset", asset);
  report("crash", asset);
  for (let column = 1; column <= 6; column++) {
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: fail(column) }));
  }
  await Promise.resolve();
  expect(sent).toHaveBeenCalledTimes(5);
  expect(body(0).kind).toBe("asset");
  expect(body(4)).toMatchObject({ kind: "uncaught", location: "/assets/index-example.js:1:5" });
});

test("an unreadable success has its number; a failure, a lost connection and the report's own answer are ignored", async () => {
  const { call } = await import("./client");
  const ask = () => call("account.show", {}).catch((reason) => {
    window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason }));
  });
  sent.mockResolvedValueOnce(new Response(marker, { status: 500 })).mockRejectedValueOnce(new TypeError("Failed to fetch"));
  await ask();
  await ask();
  expect(sent).toHaveBeenCalledTimes(2);
  sent.mockResolvedValueOnce(new Response(marker, { headers: { "x-request-id": "7k2m9xqd" } }));
  await ask();
  expect(sent).toHaveBeenCalledTimes(4);
  expect(body(3)).toEqual({ build: "/assets/index-example1.js", kind: "answer", page: "/c/:channel", error: "SyntaxError", request: "7k2m9xqd", version: "this" });
  expect(JSON.stringify(sent.mock.calls)).not.toContain(marker);
});
