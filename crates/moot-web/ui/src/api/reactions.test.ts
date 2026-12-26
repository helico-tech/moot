import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { applyEvent, type Event } from "./events";
import { changed, listKey, lookAgain, type Message, type Page, patchPage, readPage } from "./messages";
import { react } from "./reactions";

const message = (id: number, more: Partial<Message> = {}) => ({ id, channel_id: 1, user_id: 2, text: "", thread_id: null, nonce: null, created_at: id, edited_at: null, deleted_at: null, reply_count: 0, reactions: [], ...more }) as unknown as Message;
const page = (...items: Message[]) => ({ items, has_older: false, has_newer: false, root: null }) as unknown as Page;
const event = (what: "added" | "removed", user_id: number, emoji = "🎉", message_id = 1): Event => ({ seq: 9, at: 1, type: `reaction.${what}`, data: { channel_id: 1, message_id, emoji, user_id } });
const by = (emoji: string, ...user_ids: number[]) => ({ emoji, user_ids });
const cache = (start: Page) => {
  const qc = new QueryClient();
  qc.setQueryData<Page>(listKey(1), start);
  return { qc, now: () => qc.getQueryData<Page>(listKey(1))!.items[0]!.reactions };
};

/** The server's side: it holds each call until it is answered. */
function server() {
  const asked: string[] = [], held: ((answer: Response) => void)[] = [];
  vi.stubGlobal("fetch", (url: string) => { asked.push(url.split("/").at(-1)!); return new Promise<Response>((answer) => held.push(answer)); });
  const answer = async (body: unknown = {}, status = 200) => { held.shift()!(Response.json(body, { status })); await new Promise((then) => setTimeout(then)); };
  return { asked, answer };
}
afterEach(() => vi.unstubAllGlobals());

test("a reaction comes and goes, and each event twice is once", () => {
  const { qc, now } = cache(page(message(1), message(2)));
  const steps: [Event, ReturnType<typeof by>[]][] = [
    [event("added", 3), [by("🎉", 3)]],
    [event("added", 4, "👀"), [by("🎉", 3), by("👀", 4)]],
    [event("added", 4), [by("🎉", 3, 4), by("👀", 4)]],
    [event("removed", 3), [by("🎉", 4), by("👀", 4)]],
    [event("removed", 4), [by("👀", 4)]],
  ];
  for (const [one, expected] of steps) {
    applyEvent(qc, one);
    expect(now()).toEqual(expected);
    applyEvent(qc, one);
    expect(now()).toEqual(expected);
  }
  expect(qc.getQueryData<Page>(listKey(1))!.items[1]!.reactions).toEqual([]);
});

test("it finds its message in a thread and among those that wait, and leaves other lists alone", () => {
  const start = { ...page(message(5)), root: message(1), beyond: [message(9)] };
  expect(patchPage(start, event("added", 3)).root!.reactions).toEqual([by("🎉", 3)]);
  expect(patchPage(start, event("added", 3, "🎉", 9)).beyond![0]!.reactions).toEqual([by("🎉", 3)]);
  expect(patchPage(start, event("added", 3, "🎉", 7))).toBe(start);
});

test("a list that the server read before a reaction gets it when it arrives", async () => {
  const { answer } = server(), qc = new QueryClient(), read = readPage(1);
  applyEvent(qc, event("added", 3));
  await answer(page(message(1)));
  expect((await read).items[0]!.reactions).toEqual([by("🎉", 3)]);
});

test("the late answer to an edit does not take away a reaction that came after it", () => {
  const { qc, now } = cache(page(message(1))), edited = message(1, { text: "new", edited_at: 50 });
  applyEvent(qc, { seq: 8, at: 50, type: "message.updated", data: { message: edited, thread: null } });
  applyEvent(qc, event("added", 3));
  changed(qc, edited);
  expect(now()).toEqual([by("🎉", 3)]);
});

test("mine shows at once, and quick presses go out one after the other", async () => {
  const { asked, answer } = server(), { qc, now } = cache(page(message(1)));
  void react(qc, message(1), "🎉", 1, true);
  expect(now()).toEqual([by("🎉", 1)]);
  void react(qc, message(1, { reactions: [by("🎉", 1)] }), "🎉", 1, false);
  expect(now()).toEqual([]);
  expect(asked).toEqual(["message.react"]);
  applyEvent(qc, event("added", 1)); // what I wanted before
  expect(now()).toEqual([]);
  await answer();
  expect(asked).toEqual(["message.react", "message.unreact"]);
  applyEvent(qc, event("removed", 1));
  await answer();
  expect(now()).toEqual([]);
  applyEvent(qc, event("added", 1)); // from another tab
  expect(now()).toEqual([by("🎉", 1)]);
});

test("a deletion of mine counts, also by a clock that is behind", () => {
  const { qc } = cache(page(message(1, { edited_at: 50 }), message(2)));
  changed(qc, message(1, { deleted_at: 40 }));
  expect(qc.getQueryData<Page>(listKey(1))!.items.map(({ id }) => id)).toEqual([2]);
});

test("when an answer is lost, the event that came meanwhile says what is there", async () => {
  const lost = async (told?: Event) => {
    let lose = () => {};
    vi.stubGlobal("fetch", () => new Promise((_, no) => { lose = () => no(new TypeError("Failed to fetch")); }));
    const { qc, now } = cache(page(message(1))), done = react(qc, message(1), "🎉", 1, true);
    if (told) applyEvent(qc, told);
    lose();
    await done;
    return now();
  };
  expect(await lost(event("added", 1))).toEqual([by("🎉", 1)]);
  expect(await lost()).toEqual([]);
});

test("looking again brings what no event has told of the messages that are there", async () => {
  const { answer } = server(), { qc } = cache({ ...page(message(1), message(2), message(3)), has_newer: true }), items = () => qc.getQueryData<Page>(listKey(1))!.items;
  lookAgain(qc, 1);
  changed(qc, message(3, { deleted_at: 9 })); // mine, after the server has read it
  await answer(page(message(1, { reactions: [by("👀", 3)] }), message(3), message(4)));
  expect(items()).toEqual([message(1, { reactions: [by("👀", 3)] })]);
});

test("what the server refuses is undone, and what is there already is not asked for", async () => {
  const { asked, answer } = server(), old = message(1, { reactions: [by("👀", 1, 3)] }), { qc, now } = cache(page(old));
  void react(qc, old, "👀", 1, true);
  expect(asked).toEqual([]);
  void react(qc, old, "🎉", 1, true);
  void react(qc, old, "👀", 1, false);
  expect(now()).toEqual([by("👀", 3), by("🎉", 1)]);
  const refused = { error: { code: "conflict", message: "#general is archived.", field: null, retry_after: null } };
  await answer(refused, 409);
  await answer(refused, 409);
  expect(now()).toEqual([by("👀", 3, 1)]);
});
