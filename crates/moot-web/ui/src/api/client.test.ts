import { afterEach, expect, test, vi } from "vitest";
import { call, onSignedOut } from "./client";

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

test("what belongs to a workspace is asked for at the one of the page, and what belongs to the server is not", async () => {
  const asked: string[] = [];
  vi.stubGlobal("fetch", (path: string) => { asked.push(path); return Promise.resolve(Response.json({})); });
  await call("client.boot", {});
  await call("account.show", {});
  await call("auth.logout", {});
  expect(asked).toEqual(["/test/api/v1/client.boot", "/api/v1/account.show", "/api/v1/auth.logout"]);
});
