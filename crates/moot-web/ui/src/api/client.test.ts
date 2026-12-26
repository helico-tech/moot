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

test("what belongs to a workspace is asked for at the one of the page, and what belongs to the server is not", async () => {
  const asked: string[] = [];
  vi.stubGlobal("fetch", (path: string) => { asked.push(path); return Promise.resolve(Response.json({})); });
  await call("client.boot", {});
  await call("account.show", {});
  await call("auth.logout", {});
  expect(asked).toEqual(["/test/api/v1/client.boot", "/api/v1/account.show", "/api/v1/auth.logout"]);
});
