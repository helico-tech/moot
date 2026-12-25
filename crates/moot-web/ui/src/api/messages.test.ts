import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { applyEvent, BOOT, type Boot, type Event, startOver } from "./events";
import { listKey, loadNewer, loadOlder, lookAgain, type Message, type Page, patchPage, put, readPage } from "./messages";

const message = (id: number, more: Partial<Message> = {}): Message => ({
  id, channel_id: 1, user_id: 2, text: `number ${id}`, thread_id: null, nonce: null, created_at: id * 1000, edited_at: null, deleted_at: null,
  reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], mentions: [], notifies: [], files: [], ...more,
} as Message);
const page = (ids: number[], more: Partial<Page> = {}): Page => ({ items: ids.map((id) => message(id)), has_older: false, has_newer: false, root: null, ...more } as Page);
const created = (m: Message, seq = m.id): Event => ({ seq, at: 1, type: "message.created", data: { message: m, thread: null } });
const ids = (from: Page | undefined) => from?.items.map(({ id }) => id);

/** The server's side: what `message.list` answers, once it does. */
function server(...answers: (Page | Error)[]) {
  const asked: unknown[] = [], held: (() => void)[] = [];
  vi.stubGlobal("fetch", async (_: string, { body }: { body: string }) => {
    asked.push(JSON.parse(body));
    const answer = answers.shift()!;
    await new Promise<void>((go) => held.push(go));
    if (answer instanceof Error) throw answer;
    return Response.json(answer);
  });
  return { asked, answer: () => held.shift()!() };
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

test("the messages that came between reading and joining a channel are looked for", async () => {
  const { qc, now } = cache(page([1])), { asked, answer } = server(page([2], { has_older: true }));
  const channel = { id: 1, kind: "public", name: "photography" } as never;
  qc.setQueryData<Boot>(BOOT, { me: { user: { id: 1 } }, channels: [] } as unknown as Boot);
  applyEvent(qc, { seq: 1, at: 1, type: "member.joined", data: { channel, user_id: 7, by_id: 7 } });
  expect(asked).toEqual([]);
  applyEvent(qc, { seq: 2, at: 1, type: "member.joined", data: { channel, user_id: 1, by_id: 1 } });
  answer();
  await vi.waitFor(() => expect(ids(now())).toEqual([1, 2]));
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
    const loading = loadNewer(qc, 1); // the server has read them, before number 14
    await again(qc);
    answer();
    await vi.waitFor(() => expect(asked, name).toEqual(Array(2).fill({ channel: 1, limit: 50, after: 11 })));
    answer();
    await loading;
    applyEvent(qc, created(message(15)));
    expect([ids(now()), now()!.has_newer], name).toEqual([[10, 11, 12, 13, 14, 15], false]);
  }
});
