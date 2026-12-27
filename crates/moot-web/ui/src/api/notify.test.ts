import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { BOOT, type Boot } from "./events";
import { setMyNotify, setNotify } from "./notify";

/** The server's side: it holds each call until it is answered. */
function server() {
  const asked: string[] = [], held: ((answer: Response) => void)[] = [];
  vi.stubGlobal("fetch", (_: string, { body }: RequestInit) => { asked.push((JSON.parse(body as string) as { notify: string }).notify); return new Promise<Response>((answer) => held.push(answer)); });
  const answer = async (body: unknown = {}, status = 200) => { held.shift()!(Response.json(body, { status })); await new Promise((then) => setTimeout(then)); };
  return { asked, answer };
}
afterEach(() => vi.unstubAllGlobals());

function cache() {
  const qc = new QueryClient();
  qc.setQueryData(BOOT, { channels: [{ id: 1, me: { notify: null } }, { id: 2, me: { notify: "all" } }] });
  return { qc, now: () => qc.getQueryData<Boot>(BOOT)!.channels.map(({ me }) => me!.notify) };
}

test("a level shows at once, and is undone when the server refuses", async () => {
  const { asked, answer } = server(), { qc, now } = cache();
  const works = setNotify(qc, 1, "none");
  expect(now()).toEqual(["none", "all"]);
  await answer();
  await works;
  const refused = setNotify(qc, 1, "all");
  expect(now()).toEqual(["all", "all"]);
  await answer({ error: { code: "internal", message: "No." } }, 500);
  await refused;
  expect(now()).toEqual(["none", "all"]);
  expect(asked).toEqual(["none", "all"]);
});

test("of quick choices one is on its way at a time, and the last one counts", async () => {
  const { asked, answer } = server(), { qc, now } = cache();
  const works = setNotify(qc, 1, "none");
  void setNotify(qc, 1, "all");
  void setNotify(qc, 1, "mentions");
  expect(asked).toEqual(["none"]);
  await answer();
  expect(now()).toEqual(["mentions", "all"]);
  await answer();
  await works;
  expect([asked, now()]).toEqual([["none", "mentions"], ["mentions", "all"]]);
});

test("my own level is that of the channels without one, and is undone when the server refuses", async () => {
  const { asked, answer } = server(), qc = new QueryClient(), now = () => qc.getQueryData<Boot>(BOOT)!;
  qc.setQueryData(BOOT, { me: { notify: "mentions" }, channels: [{ id: 1, me: { notify: null } }] });
  const works = setMyNotify(qc, "all"), other = setNotify(qc, 1, "none"); // one does not wait for the other
  expect([now().me.notify, now().channels[0]!.me!.notify]).toEqual(["all", "none"]);
  await answer({ error: { code: "internal", message: "No." } }, 500);
  await answer();
  await Promise.all([works, other]);
  expect([asked, now().me.notify, now().channels[0]!.me!.notify]).toEqual([["all", "none"], "mentions", "none"]);
});
