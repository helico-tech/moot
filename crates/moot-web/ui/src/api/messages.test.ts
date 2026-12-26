import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { applyEvent, BOOT, type Boot, type Event, startOver } from "./events";
import { listKey, loadNewer, loadOlder, lookAgain, type Message, type Page, patchPage, put, readPage } from "./messages";
import { UNSENT } from "./unsent";

const message = (id: number, more: Partial<Message> = {}): Message => ({
  id, channel_id: 1, user_id: 2, text: `number ${id}`, thread_id: null, nonce: null, created_at: id * 1000, edited_at: null, deleted_at: null,
  reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], mentions: [], notifies: [], files: [], ...more,
} as Message);
const page = (ids: number[], more: Partial<Page> = {}): Page => ({ items: ids.map((id) => message(id)), has_older: false, has_newer: false, root: null, ...more } as Page);
const created = (m: Message, seq = m.id): Event => ({ seq, at: 1, type: "message.created", data: { message: m, thread: null } });
const ids = (from: Page | undefined) => from?.items.map(({ id }) => id);

/** The server's side: what `message.list` answers, once it does. What is loaded and read again, 200 at a time, is in `again`: `reread` says what that gets, at once, and without it there is no answer. */
function server(...answers: (Page | Error)[]) {
  const asked: unknown[] = [], again: unknown[] = [], held: (() => void)[] = [];
  let loaded: Page | Error | undefined;
  vi.stubGlobal("fetch", async (_: string, { body }: { body: string }) => {
    const input = JSON.parse(body) as { limit?: number };
    if (input.limit === 200) {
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

test("the messages that came between reading and joining a channel are looked for", async () => {
  const { qc, now } = cache(page([1])), { asked, again, answer } = server(page([2], { has_older: true }));
  const channel = { id: 1, kind: "public", name: "photography" } as never;
  qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [] } as unknown as Boot);
  applyEvent(qc, { seq: 1, at: 1, type: "member.joined", data: { channel, user_id: 7, by_id: 7 } });
  expect(asked).toEqual([]);
  applyEvent(qc, { seq: 2, at: 1, type: "member.joined", data: { channel, user_id: 1, by_id: 1 } });
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2]));
  await vi.waitFor(() => expect(again).toEqual([{ channel: 1, limit: 200, after: 0 }]));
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
  const ways = {
    "joining a channel": (qc: QueryClient) => {
      qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [] } as unknown as Boot);
      applyEvent(qc, { seq: 1, at: 1, type: "member.joined", data: { channel: { id: 1, kind: "public" } as never, user_id: 1, by_id: 1 } });
    },
    "a reset": startOver,
  };
  for (const [name, again] of Object.entries(ways)) {
    const { qc, now } = cache(page([10, 11], { has_newer: true })), { asked, answer } = server(page([12, 13]), page([12, 13, 14]));
    const stop = new QueryObserver(qc, { queryKey: listKey(1), queryFn: () => new Promise<Page>(() => {}), staleTime: Infinity }).subscribe(() => {}); // somebody looks at it
    const loading = loadNewer(qc, 1); // the server has read them, before number 14
    await again(qc);
    answer();
    await vi.waitFor(() => expect(asked, name).toEqual(Array(2).fill({ channel: 1, limit: 50, after: 11 })));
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
