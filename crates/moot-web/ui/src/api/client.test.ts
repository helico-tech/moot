import { afterEach, expect, test, vi } from "vitest";
import { call, onSignedOut } from "./client";

afterEach(() => vi.unstubAllGlobals());
const answer = (status: number, code: string) =>
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json({ error: { code, message: "No.", field: null, retry_after: null } }, { status })));

test("any call that nobody is signed in for is heard, but not a wrong password", async () => {
  const heard = vi.fn(), stop = onSignedOut(heard);
  answer(401, "unauthorized");
  await expect(call("auth.login", { handle: "mia", password: "wrong" })).rejects.toMatchObject({ code: "unauthorized" });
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
