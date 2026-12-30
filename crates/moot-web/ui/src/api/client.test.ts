import { afterEach, expect, test, vi } from "vitest";
import { againIn, ApiError, call, callWithHeaders, numberOf, onSignedOut, words } from "./client";

afterEach(() => vi.unstubAllGlobals());
const answer = (status: number, code: string) =>
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json({ error: { code, message: "No.", field: null, retry_after: null } }, { status })));

test("any call that nobody is signed in for is heard, but not a passkey that is not known", async () => {
  const heard = vi.fn(), stop = onSignedOut(heard);
  answer(401, "unauthorized");
  await expect(call("auth.finish", { attempt: "a", credential: {} })).rejects.toMatchObject({ code: "unauthorized" });
  expect(heard).toHaveBeenCalledTimes(0);
  await expect(call("client.boot", {})).rejects.toMatchObject({ status: 401 });
  expect(heard).toHaveBeenCalledTimes(1);
  answer(403, "forbidden");
  await expect(call("client.boot", {})).rejects.toMatchObject({ status: 403 });
  answer(401, "unauthorized");
  stop();
  await expect(call("auth.logout", {})).rejects.toMatchObject({ status: 401 });
  expect(heard).toHaveBeenCalledTimes(1);
});

test("a call that is signed out goes out once more: another tab can have changed the cookie", async () => {
  const heard = vi.fn(), stop = onSignedOut(heard), out = () => Response.json({ error: { code: "unauthorized", message: "No.", field: null, retry_after: null } }, { status: 401 });
  const fetched = vi.fn().mockImplementationOnce(() => Promise.resolve(out())).mockImplementation(() => Promise.resolve(Response.json({})));
  vi.stubGlobal("fetch", fetched);
  await expect(call("client.boot", {})).resolves.toEqual({});
  expect(fetched).toHaveBeenCalledTimes(2);
  expect(heard).not.toHaveBeenCalled();
  fetched.mockReset().mockImplementation(() => Promise.resolve(out()));
  await expect(call("client.boot", {})).rejects.toMatchObject({ status: 401 });
  expect(fetched).toHaveBeenCalledTimes(2);
  expect(heard).toHaveBeenCalledTimes(1);
  stop();
});

test.each([[502, "<h1>Bad gateway</h1>"], [503, ""], [524, "A timeout occurred"]] as const)("a non-JSON %i is no answer from moot", async (status, body) => {
  const fetch = vi.fn(async () => new Response(body, { status, headers: { "x-request-id": "7k2m9xqd" } }));
  vi.stubGlobal("fetch", fetch);
  const error = await call("client.boot", {}).catch((error: unknown) => error);
  expect(fetch).toHaveBeenCalledOnce();
  expect(error).toBeInstanceOf(ApiError);
  expect(error).toMatchObject({ status, code: "network", request: null });
  expect(words(error)).toBe("That didn’t work. Try again.");
  expect(againIn(error)).toBe(3000);
});

test("what belongs to a workspace is asked for at the one of the page, and what belongs to the server is not", async () => {
  const asked: string[] = [];
  vi.stubGlobal("fetch", (path: string) => { asked.push(path); return Promise.resolve(Response.json({})); });
  await call("client.boot", {});
  await call("account.show", {});
  await call("auth.logout", {});
  expect(asked).toEqual(["/test/api/v1/client.boot", "/api/v1/account.show", "/api/v1/auth.logout"]);
});

test("a failure has a number to show, but a refusal, a full disk and no answer have none", async () => {
  const number = "7k2m9xqd", got = async (status: number, code: string, message = "That didn’t work. Try again.") => {
    vi.stubGlobal("fetch", () => Promise.resolve(Response.json({ error: { code, message, field: null, retry_after: null, request: number } }, { status })));
    const error = await call("channel.list", {}).catch((error: unknown) => error);
    expect((error as ApiError).request).toBe(number);
    return numberOf(error);
  };
  expect(await got(500, "internal")).toBe(number);
  expect(await got(503, "unavailable")).toBe(number);
  expect(await got(507, "unavailable", "The server’s disk is full. Ask the person who runs it to make room.")).toBeUndefined();
  for (const [status, code] of [[400, "invalid"], [403, "forbidden"], [404, "not_found"], [409, "conflict"], [429, "rate_limited"]] as const) expect(await got(status, code), code).toBeUndefined();

  vi.stubGlobal("fetch", () => Promise.reject(new TypeError("Failed to fetch")));
  expect(numberOf(await call("channel.list", {}).catch((error: unknown) => error))).toBeUndefined();
  vi.stubGlobal("fetch", () => Promise.resolve(new Response("<h1>Bad gateway</h1>", { status: 502 }))); // a proxy, and not moot
  expect(numberOf(await call("channel.list", {}).catch((error: unknown) => error))).toBeUndefined();
});

test("response headers belong to that reply, not to the operation’s output or the next reply", async () => {
  const data = { version: "1", needs_setup: true }, headers = { "Moot-Deployment": "version-one" };
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json(data, { headers })));
  const reply = await callWithHeaders("server.info", {});
  expect(reply.headers.get("moot-deployment")).toBe("version-one");
  expect(reply.data).toEqual(data);
  await expect(call("server.info", {})).resolves.toEqual(data);
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json(data)));
  expect((await callWithHeaders("server.info", {})).headers.has("Moot-Deployment")).toBe(false);
});
