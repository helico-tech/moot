import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { belongTo, forget, keep, kept, writtenIn } from "@/lib/kept";
import { applyEvent, type Event } from "./events";
import { listKey, type Message, type Page } from "./messages";
import { drop, dropAll, inOrder, listed, send, sendAgain, type Unsent, unsentQuery } from "./unsent";

const ME = 1;
/** What the browser has kept, as `localStorage`. */
beforeEach(() => {
  const all: Record<string, string> = {};
  vi.stubGlobal("localStorage", Object.defineProperties(all, {
    getItem: { value: (key: string) => all[key] ?? null },
    setItem: { value: (key: string, value: string) => { all[key] = value; } },
    removeItem: { value: (key: string) => { delete all[key]; } },
  }));
  belongTo(ME, { id: 3, address: "test" });
  vi.useFakeTimers();
});
afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers(); });

/** A browser with an empty `#general` open. */
function browser() {
  const qc = new QueryClient();
  qc.setQueryData<Page>(listKey(1), { items: [] as Message[], has_older: false, has_newer: false, root: null } as unknown as Page);
  const query = new QueryObserver(qc, unsentQuery(ME)), stop = query.subscribe(() => {});
  return {
    qc,
    stop,
    unsent: () => qc.getQueryData<Unsent[]>(["unsent"])!.map(({ text, failed }) => (failed ? `${text}: not sent` : text)),
    sent: () => qc.getQueryData<Page>(listKey(1))!.items.map(({ id, text }) => `${id} ${text}`),
    kept: () => (JSON.parse(localStorage.getItem("moot.3.unsent") ?? "[]") as { text: string }[]).map(({ text }) => text),
  };
}
type Asked = { channel: number; thread_id?: number; text: string; nonce: string };
type Held = Asked & { answer: () => void; refuse: (status: number, code?: string) => void; lose: () => void; message: Message };
/** The server's side: what it was asked, each until it gets its answer. */
function server() {
  const asked: Held[] = [];
  vi.stubGlobal("fetch", (_: string, { body, signal }: { body: string; signal: AbortSignal }) => new Promise((resolve, reject) => {
    const it = JSON.parse(body) as Asked, id = asked.length + 1;
    const message = { id, channel_id: it.channel, user_id: ME, text: it.text, nonce: it.nonce, thread_id: it.thread_id ?? null, created_at: id, deleted_at: null, reply_count: 0 } as Message;
    signal.addEventListener("abort", () => reject(new DOMException("", "AbortError")));
    asked.push({
      ...it, message,
      answer: () => resolve(Response.json(message)),
      refuse: (status, code) => resolve(code ? Response.json({ error: { code, message: "No." } }, { status }) : new Response("Bad gateway", { status })),
      lose: () => reject(new TypeError("Failed to fetch")),
    });
  }));
  return asked;
}
const created = (message: Message): Event => ({ seq: message.id, at: 1, type: "message.created", data: { message, thread: null } });
/** What was started by now has gone on. */
const settle = () => vi.advanceTimersByTimeAsync(0);

test("my own message shows once, whichever comes first: its event or its answer", async () => {
  for (const event of ["first", "last"]) {
    localStorage.removeItem("moot.3.unsent");
    const { qc, unsent, sent, kept } = browser(), asked = server();
    send(qc, ME, 1, "hello");
    expect([unsent(), kept(), sent()], event).toEqual([["hello"], ["hello"], []]);
    const come = [() => applyEvent(qc, created(asked[0]!.message)), () => asked[0]!.answer()];
    for (const next of event === "first" ? come : come.toReversed()) {
      next();
      await settle();
      expect([unsent(), kept(), sent()], event).toEqual([[], [], ["1 hello"]]);
    }
  }
});

test("what was not sent goes with a channel that I am out of, and with no other", () => {
  const { qc, unsent, kept } = browser();
  server();
  send(qc, ME, 1, "here");
  send(qc, ME, 2, "there");
  dropAll(qc, 1);
  expect([unsent(), kept()]).toEqual([["there"], ["there"]]);
});

test("an answer that comes after an edit or a delete of the message does not undo it", async () => {
  for (const [type, more, left] of [["message.updated", { text: "three", edited_at: 5 }, ["1 three"]], ["message.deleted", { text: "", deleted_at: 5 }, []]] as const) {
    localStorage.removeItem("moot.3.unsent");
    const { qc, unsent, sent } = browser(), asked = server();
    send(qc, ME, 1, "thre");
    send(qc, ME, 1, "next");
    const { message, answer } = asked[0]!;
    applyEvent(qc, created(message));
    applyEvent(qc, { seq: 50, at: 5, type, data: { message: { ...message, ...more }, thread: null } });
    expect(sent(), type).toEqual(left);
    answer();
    await settle();
    expect([sent(), unsent(), asked.length], type).toEqual([left, ["next"], 2]);
  }
});

test("messages go one after the other, in the order in which they were written", async () => {
  const { qc, unsent, sent } = browser(), asked = server();
  for (const text of ["one", "two", "three"]) send(qc, ME, 1, text);
  for (const n of [1, 2, 3]) {
    expect(asked.length).toBe(n);
    asked[n - 1]!.answer();
    await settle();
  }
  expect([sent(), unsent()]).toEqual([["1 one", "2 two", "3 three"], []]);
  expect(new Set(asked.map(({ nonce }) => nonce)).size).toBe(3);
});

test("one that is refused waits, and the next one goes on; without an answer all of them wait", async () => {
  const { qc, unsent, sent, kept } = browser(), asked = server();
  for (const text of ["one", "two", "three"]) send(qc, ME, 1, text);
  asked[0]!.refuse(403, "forbidden");
  await settle();
  expect(unsent()).toEqual(["one: not sent", "two", "three"]);
  asked[1]!.refuse(502); // a proxy, and not moot
  await settle();
  expect(unsent()).toEqual(["one: not sent", "two: not sent", "three: not sent"]);
  expect(asked.length).toBe(2);

  // Again, with the same nonce.
  sendAgain(qc, asked[1]!.nonce);
  expect(unsent()).toEqual(["one: not sent", "two", "three: not sent"]);
  expect(asked[2]!.nonce).toBe(asked[1]!.nonce);
  asked[2]!.lose();
  await settle();
  sendAgain(qc, asked[1]!.nonce);
  asked[3]!.answer();
  await settle();
  drop(qc, [asked[0]!.nonce]);
  expect([unsent(), kept(), sent()]).toEqual([["three: not sent"], ["three"], ["4 two"]]);
});

test("a lost reply survives a reload, and replay settles only that nonce after a failed retry", async () => {
  const before = browser(), asked = server();
  // Same words, different messages. The second has not even gone out yet.
  for (let i = 0; i < 2; i++) send(before.qc, ME, 1, "hello");
  keep("draft.1", "still writing");
  expect(writtenIn()).toContain(1);
  const first = asked[0]!;
  first.lose();
  await settle();
  const waiting = ["hello: not sent", "hello: not sent"];
  expect(before.unsent()).toEqual(waiting);
  before.stop();

  const after = browser();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(asked).toHaveLength(1); // only a person retries
  expect(after.unsent()).toEqual(waiting);
  const nonces = (qc: QueryClient) => qc.getQueryData<Unsent[]>(["unsent"])!.map(({ nonce }) => nonce);
  const [one, two] = nonces(after.qc);
  expect(one).toBe(first.nonce);
  expect(two).not.toBe(one);
  sendAgain(after.qc, one!);
  expect(asked[1]).toMatchObject({ channel: 1, text: "hello", nonce: first.nonce });
  asked[1]!.refuse(503); // the platform's plain text, not a refusal from moot
  await settle();
  expect(after.unsent()).toEqual(waiting);
  expect(after.kept()).toEqual(["hello", "hello"]);

  for (let i = 0; i < 2; i++) {
    applyEvent(after.qc, created(first.message));
    expect([after.sent(), after.unsent(), after.kept()]).toEqual([["1 hello"], ["hello: not sent"], ["hello"]]);
    expect(nonces(after.qc)).toEqual([two]);
    expect(nonces(browser().qc)).toEqual([two]);
    expect(kept("draft.1")).toBe("still writing");
    expect(asked).toHaveLength(2);
  }
});

test("fifteen seconds without an answer is not sent, and an event that comes after all has the last word", async () => {
  const { qc, unsent, sent, kept } = browser(), asked = server();
  send(qc, ME, 1, "hello");
  await vi.advanceTimersByTimeAsync(14_999);
  expect(unsent()).toEqual(["hello"]);
  await vi.advanceTimersByTimeAsync(1);
  expect(unsent()).toEqual(["hello: not sent"]);
  applyEvent(qc, created(asked[0]!.message));
  expect([unsent(), kept(), sent()]).toEqual([[], [], ["1 hello"]]);
});

test("after a reload they are back as not sent, and nonsense in the storage is not", async () => {
  const before = browser();
  server();
  send(before.qc, ME, 1, "hello");
  const after = browser(), asked = server();
  expect(after.unsent()).toEqual(["hello: not sent"]);
  expect(asked.length).toBe(0); // a person says when

  for (const junk of ["{", "null", "7", '[null,{"nonce":1},{"nonce":"a","text":"x","channel":"1","at":1}]', `[{"nonce":"a","text":"x","channel":1,"at":${Number.MAX_SAFE_INTEGER}}]`]) {
    localStorage.setItem("moot.3.unsent", junk);
    expect(browser().unsent()).toEqual([]);
  }
});

test("without a list to hold it, what the server has taken stays here until there is one", async () => {
  const { qc, kept } = browser(), asked = server();
  const state = () => qc.getQueryData<Unsent[]>(["unsent"])!.map(({ id, text, failed }) => (failed === undefined ? `${id} ${text}` : `${text}: ${failed ? "not sent" : "on its way"}`));
  qc.removeQueries({ queryKey: listKey(1) });
  for (const text of ["one", "two", "three"]) send(qc, ME, 1, text);
  asked[0]!.answer();
  await settle();
  expect([state(), kept()]).toEqual([["1 one", "two: on its way", "three: on its way"], ["two", "three"]]);
  applyEvent(qc, created(asked[1]!.message)); // its event, and then no answer
  asked[1]!.lose();
  await settle();
  expect([state(), kept()]).toEqual([["1 one", "2 two", "three: not sent"], ["three"]]);
  expect(asked.length).toBe(2);

  const page = (ids: number[], has_newer: boolean) => ({ items: ids.map((id) => asked[id - 1]!.message), has_newer } as Page);
  listed(qc, 2, page([], false)); // another channel
  listed(qc, 1, page([1], true)); // old ones, and more to come
  expect(state()).toEqual(["2 two", "three: not sent"]);
  listed(qc, 1, page([1], false)); // the newest: what is not among them is further up
  expect([state(), kept()]).toEqual([["three: not sent"], ["three"]]);
});

test("nothing comes back when somebody has signed out meanwhile", async () => {
  const { qc, stop, unsent } = browser(), asked = server();
  send(qc, ME, 1, "hello");
  expect(unsent()).toEqual(["hello"]);
  stop();
  qc.removeQueries({ queryKey: ["unsent"] });
  forget();
  asked[0]!.lose();
  await settle();
  expect([qc.getQueryData(["unsent"]), Object.keys(localStorage)]).toEqual([undefined, []]);
});

test("what another tab has not sent stays kept, whatever this one does", async () => {
  const { qc, unsent, kept } = browser(), asked = server();
  localStorage.setItem("moot.3.unsent", JSON.stringify([{ nonce: "from another tab", channel: 1, text: "theirs", at: 1 }]));
  send(qc, ME, 1, "one");
  expect(kept()).toEqual(["theirs", "one"]);
  asked[0]!.answer();
  await settle();
  expect(kept()).toEqual(["theirs"]);
  send(qc, ME, 1, "two");
  asked[1]!.lose();
  await settle();
  expect([unsent(), kept()]).toEqual([["two: not sent"], ["theirs", "two"]]);
  drop(qc, [asked[1]!.nonce]);
  expect([unsent(), kept()]).toEqual([[], ["theirs"]]);
});

test("one that was tried again is not later than those below it", async () => {
  const { qc } = browser(), asked = server(), read = () => qc.getQueryData<Unsent[]>(["unsent"])!, day = 86_400_000;
  vi.setSystemTime(10 * day);
  for (const text of ["one", "two", "three"]) send(qc, ME, 1, text);
  asked[0]!.lose();
  await settle();
  vi.setSystemTime(11 * day);
  sendAgain(qc, asked[0]!.nonce);
  const times = (after: number) => inOrder(read(), after).map(({ text, created_at }) => `${text} ${created_at / day}`);
  expect(times(0)).toEqual(["one 11", "two 11", "three 11"]);
  expect(times(12 * day)).toEqual(["one 12", "two 12", "three 12"]);
});

test("a reply waits for its thread, and not for the channel", async () => {
  const { qc, unsent, sent } = browser(), asked = server(), thread = (root: number) => qc.getQueryData<Page>(listKey(1, root))?.items.map(({ text }) => text);
  send(qc, ME, 1, "a reply", 7);
  expect([asked[0]!.thread_id, JSON.parse(localStorage.getItem("moot.3.unsent")!)[0].thread]).toEqual([7, 7]);
  asked[0]!.answer();
  await settle();
  // There is no list of the thread yet, and that of the channel does not take it.
  listed(qc, 1, qc.getQueryData<Page>(listKey(1))!);
  expect([unsent(), sent()]).toEqual([["a reply"], []]);
  const page = { items: [asked[0]!.message], has_older: false, has_newer: false, root: { id: 7 } } as unknown as Page;
  qc.setQueryData(listKey(1, 7), page);
  listed(qc, 1, page);
  expect(unsent()).toEqual([]);

  send(qc, ME, 1, "another", 7);
  asked[1]!.answer();
  await settle();
  expect([unsent(), sent(), thread(7)]).toEqual([[], [], ["a reply", "another"]]);
});

test("its files go with it and are there after a reload, but no address that somebody made up", async () => {
  const file = { id: 5, user_id: ME, message_id: null, name: "plan.pdf", type: "application/pdf", size: 9, width: null, height: null, url: "/test/files/5/plan.pdf", created_at: 1 };
  const before = browser(), asked = server() as (Held & { file_ids: number[] })[], files = (qc: QueryClient) => qc.getQueryData<Unsent[]>(["unsent"])!.map((one) => one.files);
  send(before.qc, ME, 1, "", undefined, [file]);
  expect([asked[0]!.file_ids, files(before.qc), files(browser().qc)]).toEqual([[5], [[file]], [[file]]]);

  for (const junk of [{ ...file, url: "javascript:alert(1)" }, { ...file, url: "//example.com/x" }, { ...file, url: "/other/files/5/plan.pdf" }, { ...file, id: "5" }, null]) {
    localStorage.setItem("moot.3.unsent", JSON.stringify([{ nonce: "a", text: "x", channel: 1, at: 1, files: [junk] }]));
    expect(browser().unsent()).toEqual([]);
  }
});

test("a message with a file that an older version kept is sent after the upgrade, and shows the file where it is now", async () => {
  const file = { id: 5, user_id: ME, message_id: null, name: "plan.pdf", type: "application/pdf", size: 9, width: null, height: null, created_at: 1 };
  localStorage.setItem("moot.3.unsent", JSON.stringify([{ nonce: "a", channel: 1, text: "The plan", files: [{ ...file, url: "/files/5/plan.pdf" }], at: 1 }]));
  const { qc, unsent } = browser(), asked = server() as (Held & { file_ids: number[] })[];
  expect([unsent(), qc.getQueryData<Unsent[]>(["unsent"])![0]!.files]).toEqual([["The plan: not sent"], [{ ...file, url: "/test/files/5/plan.pdf" }]]);
  sendAgain(qc, "a");
  expect(asked).toMatchObject([{ nonce: "a", text: "The plan", file_ids: [5] }]);
  asked[0]!.answer();
  await settle();
  expect([unsent(), Object.hasOwn(localStorage, "moot.3.unsent")]).toEqual([[], false]);
});
