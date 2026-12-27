import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { applyEvent, BOOT, type Boot, type Event, startOver } from "./events";
import { changed, listKey, loadNewer, loadOlder, lookAgain, type Message, type Page, patchPage, put, readPage, withoutFile } from "./messages";
import { UNSENT } from "./unsent";

const message = (id: number, more: Partial<Message> = {}): Message => ({
  id, channel_id: 1, user_id: 2, text: `number ${id}`, thread_id: null, nonce: null, created_at: id * 1000, edited_at: null, deleted_at: null,
  reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], named_user_ids: [], for_user_ids: [], files: [], ...more,
} as Message);
const page = (ids: number[], more: Partial<Page> = {}): Page => ({ items: ids.map((id) => message(id)), has_older: false, has_newer: false, root: null, ...more } as Page);
const created = (m: Message, seq = m.id): Event => ({ seq, at: 1, type: "message.created", data: { message: m, thread: null } });
const ids = (from: Page | undefined) => from?.items.map(({ id }) => id);

/** The server's side: what `message.list` answers, once it does. What is loaded and read again, 200 at a time, is in `again`: `reread` says what that gets, at once, and without it there is no answer. */
const server = (...answers: (Page | Error)[]) => serve(true, answers);
/** For who has joined: that is asked for and answered like any other. */
const anyway = (...answers: (Page | Error)[]) => serve(false, answers);
function serve(apart: boolean, answers: (Page | Error)[]) {
  const asked: unknown[] = [], again: unknown[] = [], held: (() => void)[] = [];
  let loaded: Page | Error | undefined;
  vi.stubGlobal("fetch", async (_: string, { body }: { body: string }) => {
    const input = JSON.parse(body) as { limit?: number };
    if (apart && input.limit === 200) {
      again.push(input);
      if (loaded instanceof Error) throw loaded;
      return loaded ? Response.json(loaded) : new Promise(() => {});
    }
    asked.push(input);
    const answer = answers.shift()!;
    await new Promise<void>((go) => held.push(go));
    if (answer instanceof Error) throw answer;
    return Response.json(answer);
  });
  return { asked, again, answer: () => held.shift()!(), reread: (now: Page | Error) => { loaded = now; } };
}
afterEach(() => vi.unstubAllGlobals());

const cache = (start?: Page) => {
  const qc = new QueryClient();
  if (start) qc.setQueryData<Page>(listKey(1), start);
  return { qc, now: () => qc.getQueryData<Page>(listKey(1)) };
};

test("a new message comes at the end of its channel and of no other, and twice is once", () => {
  const { qc, now } = cache(page([1, 2]));
  const other = page([1]);
  qc.setQueryData<Page>(listKey(2), other);
  applyEvent(qc, created(message(3)));
  const once = now();
  expect(ids(once)).toEqual([1, 2, 3]);
  applyEvent(qc, created(message(3)));
  expect(now()).toEqual(once);
  expect(qc.getQueryData(listKey(2))).toBe(other);
  expect(patchPage(once!, created(message(4, { thread_id: 2 })))).toBe(once); // a reply is not in the channel
});

test("a new message moves its channel up in what the app started with", () => {
  const { qc } = cache(), channel = (id: number) => ({ id, last_message_id: id === 1 ? null : 5, last_message_at: null });
  qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [channel(1), channel(2)] } as unknown as Boot);
  const last = () => qc.getQueryData<Boot>(BOOT)!.channels.map((c) => [c.last_message_id, c.last_message_at]);
  applyEvent(qc, created(message(7)));
  expect(last()).toEqual([[7, 7000], [5, null]]);
  applyEvent(qc, created(message(6)));
  expect(last()).toEqual([[7, 7000], [5, null]]);
});

test("a message takes the place of the pending one with its nonce, and stands by its id", () => {
  const start = page([1, 5]), pending = message(900, { user_id: 1, nonce: "a" });
  const mine = put(put(start, pending), message(8, { user_id: 1, nonce: "a" }));
  expect(ids(mine)).toEqual([1, 5, 8]);
  expect(ids(put(mine, message(7)))).toEqual([1, 5, 7, 8]); // somebody else's event, overtaken by my answer
  expect(ids(put(mine, message(9, { user_id: 3, nonce: "a" })))).toEqual([1, 5, 8, 9]); // the nonce of another person
});

test("a new message that comes late does not undo its edit, nor bring it back", () => {
  const two = message(2, { text: "new", edited_at: 50_000 }), gone = message(3, { text: "", deleted_at: 90_000, reply_count: 2 });
  const start = { ...page([1]), items: [message(1), two, gone], has_newer: true, beyond: [message(9, { text: "new", edited_at: 50_000 })] };
  for (const id of [2, 3, 9]) expect(patchPage(start, created(message(id)))).toBe(start);
});

test("what is outside the loaded messages waits until the reader is there", () => {
  const start = page([10, 11], { has_older: true, has_newer: true });
  expect(put(start, message(3))).toBe(start);
  const news = put(put(start, message(30)), message(30));
  expect([ids(news), news.beyond?.map(({ id }) => id)]).toEqual([[10, 11], [30]]);
});

test("an event that overtakes the answer of the server is on the page", async () => {
  const { qc } = cache(), { answer } = server(page([1, 2]));
  const read = readPage(1);
  applyEvent(qc, created(message(3)));
  applyEvent(qc, created(message(4, { channel_id: 2 })));
  answer();
  expect(ids(await read)).toEqual([1, 2, 3]);
});

test("older messages come on top of what is there when they arrive", async () => {
  const { qc, now } = cache(page([10, 11], { has_older: true })), { asked, answer } = server(page([8, 9], { has_older: true, has_newer: true }));
  const loading = loadOlder(qc, 1);
  applyEvent(qc, created(message(12)));
  answer();
  await loading;
  expect(asked).toEqual([{ channel: 1, limit: 50, before: 10 }]);
  expect(now()).toMatchObject({ has_older: true, has_newer: false });
  expect(ids(now())).toEqual([8, 9, 10, 11, 12]);
});

test("a page that comes when the list was replaced meanwhile is dropped", async () => {
  for (const load of [loadOlder, loadNewer]) {
    const { qc, now } = cache(page([10, 11], { has_older: true, has_newer: true })), { answer } = server(page([8, 9]));
    const loading = load(qc, 1), jumped = page([50, 51], { has_older: true });
    qc.setQueryData<Page>(listKey(1), jumped);
    answer();
    await loading;
    expect(now(), load.name).toEqual(jumped);
  }
});

test("newer messages come below, and with the last of them those that events have told of", async () => {
  const { qc, now } = cache(page([10, 11], { has_newer: true })), { asked, answer } = server(page([12, 13], { has_older: true, has_newer: true }), page([14, 15], { has_older: true }));
  applyEvent(qc, created(message(15)));
  let loading = loadNewer(qc, 1);
  applyEvent(qc, created(message(16)));
  answer();
  await loading;
  expect([ids(now()), now()!.has_newer, now()!.beyond?.map(({ id }) => id)]).toEqual([[10, 11, 12, 13], true, [15, 16]]);
  loading = loadNewer(qc, 1);
  answer();
  await loading;
  expect(asked).toEqual([{ channel: 1, limit: 50, after: 11 }, { channel: 1, limit: 50, after: 13 }]);
  expect([ids(now()), now()!.has_newer, now()!.beyond]).toEqual([[10, 11, 12, 13, 14, 15, 16], false, []]);
  applyEvent(qc, created(message(17)));
  expect(ids(now())?.at(-1)).toBe(17);
});

test("looking again finds what no event has told of, before what an event has", async () => {
  const { qc, now } = cache(page([1, 2])), { answer } = server(page([3, 4], { has_older: true }));
  lookAgain(qc, 1);
  applyEvent(qc, created(message(5)));
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2, 3, 4, 5]));
  expect(now()!.has_newer).toBe(false);
});

test("more than a page of those leaves the rest for the reader, and nothing is skipped", async () => {
  const { qc, now } = cache(page([1, 2])), { answer } = server(page([3, 4], { has_older: true, has_newer: true }));
  lookAgain(qc, 1);
  applyEvent(qc, created(message(9)));
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2, 3, 4]));
  expect([now()!.has_newer, now()!.beyond?.map(({ id }) => id)]).toEqual([true, [9]]);
});

test("looking again that fails is done by the list", async () => {
  const { qc, now } = cache(page([1, 2])), { answer } = server(new Error("no network"));
  lookAgain(qc, 1);
  answer();
  await vi.waitFor(() => expect(now()!.has_newer).toBe(true));
});

/** Somebody who has the list on the screen. */
const reader = (qc: QueryClient) => new QueryObserver(qc, { queryKey: listKey(1), queryFn: ({ signal }) => readPage(1, {}, signal), staleTime: Infinity }).subscribe(() => {});

test("looking again when the last message is gone finds what came after it, however fast the server answers", async () => {
  const { qc, now } = cache(page([1, 2, 3])), { answer, reread } = server(page([4, 5], { has_older: true }));
  reread(page([1, 2, 4, 5]));
  lookAgain(qc, 1);
  await new Promise((then) => setTimeout(then));
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2, 4, 5]));
});

test("what came is not lost when the last message goes while it is looked for", async () => {
  const { qc, now } = cache(page([1, 2, 3])), { asked, answer } = server(page([4, 5], { has_older: true }), page([1, 2, 4, 5])), stop = reader(qc);
  lookAgain(qc, 1);
  applyEvent(qc, deleted(message(3)));
  answer();
  await vi.waitFor(() => expect(asked).toEqual([{ channel: 1, limit: 50, after: 3 }, { channel: 1, limit: 50 }]));
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2, 4, 5]));
  stop();
});

test("what is loaded and cannot be read again is read by the list", async () => {
  const { qc, now } = cache(page([1, 2], { has_newer: true })), { asked, answer, reread } = server(page([1, 2, 3])), stop = reader(qc);
  reread(new Error("no network"));
  lookAgain(qc, 1);
  await vi.waitFor(() => expect(asked).toEqual([{ channel: 1, limit: 50 }]));
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2, 3]));
  stop();
});

test("looking again in a thread finds new replies, and what happened to the message it hangs on", async () => {
  const { qc, now } = cache(page([1, 2, 3])), before = now(), thread = () => qc.getQueryData<Page>(listKey(1, 2))!;
  const seen = message(2, { text: "better", edited_at: 9000, reply_count: 2, reactions: [{ emoji: "👀", user_ids: [3] }] });
  for (const start of [[4], []]) {
    qc.setQueryData<Page>(listKey(1, 2), page(start, { root: message(2) }));
    const { asked, again, answer, reread } = server(page([5], { root: seen }));
    reread(page([...start, 5], { root: seen }));
    void lookAgain(qc, 1, 2);
    answer();
    await vi.waitFor(() => expect([ids(thread()), thread().root]).toEqual([[...start, 5], seen]));
    expect([asked, again]).toEqual([[{ channel: 1, thread_id: 2, limit: 50, after: start[0] ?? 0 }], [{ channel: 1, thread_id: 2, limit: 200, after: (start[0] ?? 1) - 1 }]]);
  }
  expect(now()).toBe(before);
});

test("what happened between reading and joining a channel is looked for: messages, and replies", async () => {
  const { qc, now } = cache(page([1])), { asked, answer } = anyway({ ...page([1, 2]), items: [message(1, { reply_count: 2 }), message(2)] });
  const stop = new QueryObserver(qc, { queryKey: listKey(1), queryFn: ({ signal }) => readPage(1, {}, signal), staleTime: Infinity }).subscribe(() => {});
  const channel = { id: 1, kind: "public", name: "photography" } as never;
  qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [] } as unknown as Boot);
  applyEvent(qc, { seq: 1, at: 1, type: "member.joined", data: { channel, user_id: 7, by_user_id: 7 } });
  expect(asked).toEqual([]);
  applyEvent(qc, { seq: 2, at: 1, type: "member.joined", data: { channel, user_id: 1, by_user_id: 1 } });
  await vi.waitFor(() => expect(asked.length).toBe(1));
  applyEvent(qc, created(message(3)));
  answer();
  await vi.waitFor(() => expect(counts(now())).toEqual([[1, 2], [2, 0], [3, 0]]));
  stop();
});

const joins = (qc: QueryClient) => {
  qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [] } as unknown as Boot);
  applyEvent(qc, { seq: 1, at: 1, type: "member.joined", data: { channel: { id: 1, kind: "public" } as never, user_id: 1, by_user_id: 1 } });
};
/** Somebody looks at the channel, or at a thread in it, until they leave. */
const looks = (qc: QueryClient, thread?: number) =>
  new QueryObserver(qc, { queryKey: listKey(1, thread), queryFn: ({ signal }) => readPage(1, { thread_id: thread }, signal), staleTime: Infinity, retry: false }).subscribe(() => {});

test("who joins and leaves before the answer still gets what no event has told of, in the channel and in a thread", async () => {
  // 3 and 5 came before they joined, and 6 and 7 after it. The first message was edited, and has a reply more.
  const { qc, now } = cache(page([1, 2])), { asked, answer } = anyway(
    { ...page([1, 2, 3]), items: [message(1, { text: "better", edited_at: 9000 }), message(2, { reply_count: 2 }), message(3)] },
    page([4, 5], { root: message(2, { reply_count: 2 }) }),
  );
  const thread = () => qc.getQueryData<Page>(listKey(1, 2));
  qc.setQueryData<Page>(listKey(1, 2), page([4], { root: message(2, { reply_count: 1 }) }));
  const leaves = [looks(qc), looks(qc, 2)];
  joins(qc);
  await vi.waitFor(() => expect(asked).toEqual([{ channel: 1, limit: 200, after: 0 }, { channel: 1, thread_id: 2, limit: 200, after: 3 }]));
  applyEvent(qc, created(message(6))); // the one before they leave, the other after it
  for (const leave of leaves) leave();
  applyEvent(qc, reply("message.created", message(7), 3, [2]));
  answer();
  answer();
  await vi.waitFor(() => expect([counts(now()), ids(thread())]).toEqual([[[1, 0], [2, 3], [3, 0], [6, 0]], [4, 5, 7]]));
  expect([now()!.items[0]!.text, now()!.has_newer, thread()!.has_newer, thread()!.root!.reply_count]).toEqual(["better", false, false, 3]);
});

test("when what came before joining cannot be read, no list looks complete without it", async () => {
  for (const stays of [true, false]) {
    const { qc, now } = cache(page([1, 2])), { asked, answer } = anyway(new Error("no network"), page([3, 4], { has_older: true })), leave = looks(qc);
    joins(qc);
    await vi.waitFor(() => expect(asked.length).toBe(1));
    applyEvent(qc, created(message(4)));
    if (!stays) leave();
    answer();
    if (!stays) {
      await vi.waitFor(() => expect(now()).toBeUndefined()); // the next one who looks reads it
      continue;
    }
    await vi.waitFor(() => expect([ids(now()), now()!.has_newer]).toEqual([[1, 2], true]));
    const loading = loadNewer(qc, 1);
    await vi.waitFor(() => expect(asked[1]).toEqual({ channel: 1, limit: 50, after: 2 }));
    answer();
    await loading;
    expect([ids(now()), now()!.has_newer]).toEqual([[1, 2, 3, 4], false]);
    leave();
  }
});

test("after joining, a list or a thread that nobody looked at is read from the server, and has no hole", async () => {
  const { qc, now } = cache(page([1, 2])), { asked, answer } = server(page([1, 2, 6, 7]), page([3, 4, 5], { root: message(2, { reply_count: 3 }) }));
  const other = page([1]), thread = () => qc.getQueryData<Page>(listKey(1, 2));
  qc.setQueryData<Page>(listKey(1, 2), page([3], { root: message(2, { reply_count: 1 }) }));
  qc.setQueryData<Page>(listKey(2), other);
  qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [] } as unknown as Boot);
  applyEvent(qc, { seq: 1, at: 1, type: "member.joined", data: { channel: { id: 1, kind: "public" } as never, user_id: 1, by_user_id: 1 } });
  applyEvent(qc, reply("message.created", message(5), 3, [2])); // no event has told of 4 and 6
  applyEvent(qc, created(message(7)));
  const stops = [undefined, 2].map((thread) => new QueryObserver(qc, { queryKey: listKey(1, thread), queryFn: ({ signal }) => readPage(1, { thread_id: thread }, signal), staleTime: Infinity }).subscribe(() => {}));
  expect(asked.length).toBe(2);
  answer();
  answer();
  await vi.waitFor(() => expect([ids(now()), ids(thread())]).toEqual([[1, 2, 6, 7], [3, 4, 5]]));
  expect(qc.getQueryData(listKey(2))).toBe(other);
  for (const stop of stops) stop();
});

test("a list that is on its way starts over when events can have told of too little", async () => {
  const ways = { "joining a channel": (qc: QueryClient) => lookAgain(qc, 1), "a reset": startOver };
  for (const [name, again] of Object.entries(ways)) for (const before of [undefined, page([1])]) {
    const { qc, now } = cache(before), { asked, answer } = server(page([1]), page([1, 2]));
    const stop = new QueryObserver(qc, { queryKey: listKey(1), queryFn: ({ signal }) => readPage(1, {}, signal) }).subscribe(() => {});
    expect(asked.length).toBe(1); // and the server has read it, before number 2
    void again(qc);
    await vi.waitFor(() => expect(asked.length, name).toBe(2));
    answer();
    answer();
    await vi.waitFor(() => expect(ids(now()), name).toEqual([1, 2]));
    applyEvent(qc, created(message(3)));
    expect(ids(now()), name).toEqual([1, 2, 3]);
    stop();
  }
});

test("newer messages that are on their way are read once more when events can have told of too little", async () => {
  const newer = { channel: 1, limit: 50, after: 11 };
  // Joining also reads what is loaded once more.
  const ways = { "joining a channel": { again: joins, run: [{ channel: 1, limit: 200, after: 9 }] }, "a reset": { again: startOver, run: [] } };
  for (const [name, { again, run }] of Object.entries(ways)) {
    const { qc, now } = cache(page([10, 11], { has_newer: true })), { asked, answer } = anyway(page([12, 13]), ...run.map(() => page([10, 11], { has_newer: true })), page([12, 13, 14]));
    const stop = new QueryObserver(qc, { queryKey: listKey(1), queryFn: () => new Promise<Page>(() => {}), staleTime: Infinity }).subscribe(() => {}); // somebody looks at it
    const loading = loadNewer(qc, 1); // the server has read them, before number 14
    await again(qc);
    answer();
    await vi.waitFor(() => expect(asked, name).toEqual([newer, ...run, newer]));
    for (const _ of run) answer();
    await vi.waitFor(() => expect(qc.getQueryState(listKey(1))!.dataUpdateCount, name).toBe(2)); // read once more, or told that it is behind
    answer();
    await loading;
    applyEvent(qc, created(message(15)));
    expect([ids(now()), now()!.has_newer], name).toEqual([[10, 11, 12, 13, 14, 15], false]);
    stop();
  }
});

test("after a reset a list that nobody looked at is read from the server, and has no hole", async () => {
  const { qc, now } = cache(page([1, 2])), { asked, answer } = server(page([1, 2, 3, 4, 5])), mine = [message(9, { nonce: "a" })];
  qc.setQueryData(UNSENT, mine);
  await startOver(qc);
  applyEvent(qc, created(message(5)));
  const stop = new QueryObserver(qc, { queryKey: listKey(1), queryFn: ({ signal }) => readPage(1, {}, signal), staleTime: Infinity }).subscribe(() => {});
  expect(asked.length).toBe(1);
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2, 3, 4, 5]));
  expect(qc.getQueryData(UNSENT)).toBe(mine);
  stop();
});

const edited = (m: Message): Event => ({ seq: 100, at: 1, type: "message.updated", data: { message: m, thread: null } });
const deleted = (m: Message): Event => ({ seq: 101, at: 1, type: "message.deleted", data: { message: { ...m, text: "", deleted_at: 90_000 }, thread: null } });

test("a message that is changed stays where it is, and twice is once", () => {
  const { qc, now } = cache(page([1, 2, 3])), other = page([2]);
  qc.setQueryData<Page>(listKey(2), other);
  const two = message(2, { text: "new", edited_at: 50_000 });
  applyEvent(qc, edited(two));
  const once = now();
  expect(once?.items).toEqual([message(1), two, message(3)]);
  applyEvent(qc, edited(two));
  expect(now()).toEqual(once);
  expect(qc.getQueryData(listKey(2))).toBe(other);
  // The answer to an older change of mine, overtaken by the event of a newer one.
  expect(patchPage(once!, edited(message(2, { text: "older", edited_at: 40_000 })))).toBe(once);
});

test("a message that is deleted goes, unless it has replies", () => {
  const { qc, now } = cache(page([1, 2, 3]));
  applyEvent(qc, deleted(message(2)));
  expect(ids(now())).toEqual([1, 3]);
  applyEvent(qc, deleted(message(3, { reply_count: 2 })));
  expect(now()?.items.at(-1)).toMatchObject({ id: 3, text: "", deleted_at: 90_000 });
  applyEvent(qc, edited(message(3, { text: "back", edited_at: 95_000 }))); // nothing brings it back
  expect(now()?.items.at(-1)?.text).toBe("");
});

test("a change of a message that is not loaded brings nothing", () => {
  const start = page([10, 11], { has_older: true, has_newer: true, beyond: [message(30), message(31)] });
  for (const id of [3, 20, 99]) {
    expect(patchPage(start, edited(message(id, { edited_at: 1 })))).toBe(start);
    expect(patchPage(start, deleted(message(id)))).toBe(start);
  }
  const next = patchPage(patchPage(start, edited(message(30, { text: "new", edited_at: 1 }))), deleted(message(31)));
  expect(next.beyond?.map(({ id, text }) => [id, text])).toEqual([[30, "new"]]);
  expect(patchPage(start, edited(message(10, { thread_id: 2, edited_at: 1 })))).toBe(start); // a reply is not in the channel
});

test("a change that overtakes the answer of the server is on the page", async () => {
  const { qc } = cache(), { answer } = server(page([1, 2, 3]));
  const read = readPage(1);
  applyEvent(qc, edited(message(1, { text: "new", edited_at: 50_000 })));
  applyEvent(qc, deleted(message(2)));
  answer();
  expect((await read).items.map(({ id, text }) => [id, text])).toEqual([[1, "new"], [3, "number 3"]]);
});

test("an older page that comes after a change has it too", async () => {
  const { qc, now } = cache(page([10], { has_older: true })), { answer } = server(page([8, 9], { has_newer: true }));
  const loading = loadOlder(qc, 1);
  applyEvent(qc, deleted(message(9)));
  answer();
  await loading;
  expect(ids(now())).toEqual([8, 10]);
});

/** A reply to number 2, and what the thread is after it. */
const reply = (type: "message.created" | "message.updated" | "message.deleted", m: Message, count: number, users: number[]): Event =>
  ({ seq: 200 + m.id, at: 1, type, data: { message: { ...m, thread_id: 2 }, thread: { id: 2, reply_count: count, last_reply_at: count ? 9000 : null, reply_user_ids: users } } });
const counts = (from: Page | undefined) => from?.items.map(({ id, reply_count }) => [id, reply_count]);

test("a reply is in its thread, and the channel only counts it; twice is once", () => {
  const { qc, now } = cache(page([1, 2, 3])), thread = () => qc.getQueryData<Page>(listKey(1, 2)), other = page([], { root: message(3) });
  qc.setQueryData<Page>(listKey(1, 2), page([], { root: message(2) }));
  qc.setQueryData<Page>(listKey(1, 3), other);
  const come = [reply("message.created", message(4), 1, [2]), reply("message.created", message(5, { user_id: 3 }), 2, [3, 2])];
  for (const event of come) applyEvent(qc, event);
  expect(counts(now())).toEqual([[1, 0], [2, 2], [3, 0]]);
  expect(now()!.items[1]).toMatchObject({ last_reply_at: 9000, reply_user_ids: [3, 2], text: "number 2" });
  expect([ids(thread()), thread()!.root!.reply_count]).toEqual([[4, 5], 2]);
  expect(qc.getQueryData(listKey(1, 3))).toBe(other);

  const [channel, before] = [now(), thread()];
  applyEvent(qc, come[1]!);
  expect(now()).toBe(channel);
  expect(thread()).toEqual(before);

  applyEvent(qc, reply("message.updated", message(4, { text: "new", edited_at: 1 }), 2, [3, 2]));
  expect(thread()!.items[0]!.text).toBe("new");
  applyEvent(qc, reply("message.deleted", message(5, { text: "", deleted_at: 1 }), 1, [2]));
  expect([ids(thread()), thread()!.root!.reply_count, counts(now())![1]]).toEqual([[4], 1, [2, 1]]);
});

test("a deleted root stays as long as it has replies, also when it is beyond what is loaded", () => {
  const root = message(2, { text: "", deleted_at: 5, reply_count: 1, reply_user_ids: [2] }), last = reply("message.deleted", message(4, { text: "", deleted_at: 9 }), 0, []);
  const start = page([1, 2, 3]), left = patchPage(start, { seq: 1, at: 1, type: "message.deleted", data: { message: root, thread: null } });
  expect(left.items[1]).toEqual(root);
  expect(ids(patchPage(left, last))).toEqual([1, 3]);
  expect(patchPage(page([1], { has_newer: true, beyond: [root] }), last).beyond).toEqual([]);

  const thread = patchPage(page([4], { root: message(2, { reply_count: 1 }) }), { seq: 1, at: 1, type: "message.deleted", data: { message: root, thread: null } });
  expect([thread.root, ids(thread)]).toEqual([root, [4]]);
  // An older change of it that comes late.
  expect(patchPage(thread, edited(message(2, { edited_at: 1 })))).toBe(thread);
});

test("the answer to my own change leaves the thread as it is, when a reply was faster", () => {
  const { qc, now } = cache(page([1, 2, 3])), thread = () => qc.getQueryData<Page>(listKey(1, 2))!, two = message(2, { text: "new", edited_at: 50_000 });
  qc.setQueryData<Page>(listKey(1, 2), page([], { root: message(2) }));
  applyEvent(qc, edited(two));
  applyEvent(qc, reply("message.created", message(4), 1, [2]));
  changed(qc, two);
  for (const root of [now()!.items[1], thread().root]) expect(root).toEqual({ ...two, reply_count: 1, last_reply_at: 9000, reply_user_ids: [2] });
  // The question whether to delete it was asked before the reply.
  changed(qc, { ...two, text: "", deleted_at: 60_000 });
  for (const root of [now()!.items[1], thread().root]) expect(root).toMatchObject({ text: "", deleted_at: 60_000, reply_count: 1 });
  changed(qc, { ...message(4, { thread_id: 2 }), text: "", deleted_at: 60_000 }); // a reply of mine
  expect(ids(thread())).toEqual([]);
});

test("a file that I delete goes from its message, and with the last one the message goes when it has no text", () => {
  const file = (id: number) => ({ id, name: `${id}.png` }) as Message["files"][number], two = message(2, { text: "", files: [file(7), file(8)], reactions: [{ emoji: "👍", user_ids: [2] }] });
  const { qc, now } = cache({ ...page([1, 2, 3]), items: [message(1, { files: [file(9)] }), two, message(3)] });
  withoutFile(qc, two, 7);
  expect(now()!.items[1]).toEqual({ ...two, files: [file(8)] });
  const once = now();
  withoutFile(qc, two, 7); // the event was faster
  expect(now()).toBe(once);
  withoutFile(qc, two, 8);
  expect(ids(now())).toEqual([1, 3]);
  withoutFile(qc, message(1), 9);
  expect(now()!.items[0]).toEqual(message(1));
});

test("a root of mine that went with the answer is back when a reply was there before that", () => {
  const root = message(2, { reply_count: 1, last_reply_at: 9000, reply_user_ids: [2] });
  const { qc, now } = cache(page([1, 2, 3]));
  changed(qc, { ...message(2), text: "", deleted_at: 60_000 });
  expect(ids(now())).toEqual([1, 3]);
  applyEvent(qc, reply("message.created", message(4), 1, [2]));
  applyEvent(qc, deleted(root));
  expect(now()!.items.map(({ id, deleted_at, reply_count }) => [id, deleted_at, reply_count])).toEqual([[1, null, 0], [2, 90_000, 1], [3, null, 0]]);
  // Outside what is loaded the reader gets there.
  const middle = page([10, 11], { has_older: true, has_newer: true });
  for (const id of [2, 30]) expect(patchPage(middle, deleted({ ...root, id }))).toBe(middle);
});

test("a reply that overtakes the answer of the server is on both pages", async () => {
  const { qc } = cache(), { asked, answer } = server(page([1, 2]), page([], { root: message(2) }));
  const read = [readPage(1), readPage(1, { thread_id: 2 })];
  applyEvent(qc, reply("message.created", message(4), 1, [2]));
  answer();
  answer();
  const [channel, thread] = await Promise.all(read);
  expect([counts(channel), ids(thread), thread!.root!.reply_count]).toEqual([[[1, 0], [2, 1]], [4], 1]);
  expect(asked[1]).toMatchObject({ channel: 1, thread_id: 2 });
});

test("after a reset a list is behind until it is read again, whatever events come in meanwhile", async () => {
  const { qc, now } = cache(page([1])), { answer } = server(page([1, 2, 3]));
  const stop = new QueryObserver(qc, { queryKey: listKey(1), queryFn: () => readPage(1), staleTime: Infinity }).subscribe(() => {}); // one that nobody looks at goes
  await startOver(qc);
  applyEvent(qc, created(message(3)));
  expect([ids(now()), now()!.behind]).toEqual([[1, 3], true]);
  await vi.waitFor(answer);
  await vi.waitFor(() => expect([ids(now()), now()!.behind]).toEqual([[1, 2, 3], undefined]));
  stop();
});
