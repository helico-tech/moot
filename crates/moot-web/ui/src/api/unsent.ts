import { defaultScheduler, notifyManager, type QueryClient, queryOptions, useQuery } from "@tanstack/react-query";
import { base } from "@/lib/address";
import { keep, kept } from "@/lib/kept";
import { ApiError, call, numberOf, type Schema } from "./client";
import { listKey, type Message, type Page, patchLists } from "./messages";

/* My own messages until the server has them: ui.md, section 6, "Sending". The browser keeps them too, so a reload loses none. */

/** Stands after every message that the server has. `failed`: it says "Not sent.", and waits for a person (Failures.tsx tells them). Without it: the server has it, and there is no list yet to hold it. */
export type Unsent = Message & { failed?: boolean; /** Of the last try, when the server did something wrong. */ request?: string };
/** What the browser keeps of one. */
type Kept = { nonce: string; channel: number; thread?: number; text: string; files?: Schema<"File">[]; at: number };

/** Where the cache keeps them. Nobody else has them, so nothing may take them out of there. */
export const UNSENT = ["unsent"] as const;
const ANSWER = 15_000; // ms until a message counts as not sent

let count = 0;
const unsent = (me: number, { nonce, channel, thread, text, files = [], at }: Kept, failed: boolean): Unsent => ({
  id: Number.MAX_SAFE_INTEGER - 1_000_000 + ++count,
  channel_id: channel, user_id: me, text, nonce, created_at: at, failed,
  thread_id: thread ?? null, edited_at: null, deleted_at: null, reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], named_user_ids: [], for_user_ids: [], files,
});

/** Before 0.7.0 the address of a file left out the workspace. What was kept then is still to be sent. */
const addressOf = (url: string) => (url.startsWith("/files/") ? base() + url : url);
const isFile = (one: Partial<Schema<"File">> | null) => Number.isSafeInteger(one?.id) && typeof one?.name === "string" && typeof one.type === "string" && Number.isSafeInteger(one.size) && typeof one.url === "string" && addressOf(one.url).startsWith(`${base()}/files/`);
/** Anybody can write into the browser's storage, also a time that no date has. */
function stored(): Kept[] {
  try {
    const all: unknown = JSON.parse(kept("unsent") ?? "[]");
    return (Array.isArray(all) ? all as Partial<Kept>[] : []).filter((one): one is Kept =>
      typeof one?.nonce === "string" && typeof one.text === "string" && Number.isSafeInteger(one.channel) && (one.thread === undefined || Number.isSafeInteger(one.thread)) && (one.files === undefined || (Array.isArray(one.files) && one.files.every(isFile))) && Number.isSafeInteger(one.at) && Math.abs(one.at!) < 8e15)
      .map((one) => (one.files ? { ...one, files: one.files.map((file) => ({ ...file, url: addressOf(file.url) })) } : one));
  } catch { return []; }
}
/** Another tab writes there too: only this one message is touched. */
const store = (nonce: string, now?: Kept) => {
  const all = [...stored().filter((one) => one.nonce !== nonce), ...(now ? [now] : [])];
  keep("unsent", all.length ? JSON.stringify(all) : "");
};

const read = (qc: QueryClient) => qc.getQueryData<Unsent[]>(UNSENT) ?? [];
/** Nothing once it is gone from the cache: then somebody else can be signed in. */
const change = (qc: QueryClient, to: (all: Unsent[]) => Unsent[]) => { qc.setQueryData<Unsent[]>(UNSENT, (all) => all && to(all)); };

/** All of them, in the order in which they were written. */
export const unsentQuery = (me: number) => queryOptions({
  queryKey: UNSENT,
  enabled: false, // nobody else has them to read
  initialData: () => stored().map((one) => unsent(me, one, true)),
  gcTime: Infinity,
});
/** Those of a channel, or of a thread in it. */
export const useUnsent = (channel: number, me: number, thread?: number) =>
  useQuery({ ...unsentQuery(me), select: (all) => all.filter((message) => message.channel_id === channel && message.thread_id === (thread ?? null)) }).data;

const writtenKey = (channel: number, thread?: number) => ["written", channel, thread ?? null] as const;
/** Another number, and a higher one, each time that something was written there. Not to be seen from `useUnsent`: the server can have a message before the page has heard that it was on its way. */
export const useWritten = (channel: number, thread?: number) => useQuery({ queryKey: writtenKey(channel, thread), enabled: false, initialData: 0 }).data;

const notSent = (all: Unsent[]) => all.filter(({ failed }) => failed);
/** Those that wait for a person, of every channel. */
export const useNotSent = (me: number) => useQuery({ ...unsentQuery(me), select: notSent }).data;

/** As they stand below a message of that time. One that was tried again has a later time than when it was written, and none below it an earlier one. */
export const inOrder = (unsent: Unsent[], time: number) => unsent.map((one) => ({ ...one, created_at: (time = Math.max(time, one.created_at)) }));

/** Puts a message at the end of its channel or its thread, and sends it. */
export function send(qc: QueryClient, me: number, channel: number, text: string, thread?: number, files: Schema<"File">[] = []) {
  const nonce = crypto.randomUUID();
  const one = { nonce, channel, ...(thread !== undefined && { thread }), text, ...(files.length > 0 && { files }), at: Date.now() };
  store(nonce, one);
  const message = unsent(me, one, false);
  // The page hears of both together, and now. By itself the cache tells it with a timer, which Chrome can hold until the key that was pressed is drawn: then the message comes a frame later.
  notifyManager.setScheduler((tell) => tell());
  try {
    notifyManager.batch(() => {
      change(qc, (all) => [...all, message]);
      qc.setQueryData<number>(writtenKey(channel, thread), message.id);
    });
  } finally {
    notifyManager.setScheduler(defaultScheduler);
  }
  void work(qc);
}

/** Sends one that failed once more. Its nonce is the same, so it cannot arrive twice. */
export function sendAgain(qc: QueryClient, nonce: string) {
  change(qc, (all) => all.map((one) => (one.nonce === nonce ? { ...one, failed: false, request: undefined, created_at: Date.now() } : one)));
  void work(qc);
}

/** The server has it. Its place is in the list, and until there is one it stays here. */
export function arrived(qc: QueryClient, message: Message) {
  const { nonce, channel_id, thread_id } = message;
  if (qc.getQueryData(listKey(channel_id, thread_id ?? undefined))) return drop(qc, [nonce]);
  if (!read(qc).some((one) => one.nonce === nonce)) return;
  store(nonce!);
  change(qc, (all) => all.map((one) => (one.nonce === nonce ? message : one)));
}

/** There is a list. What it holds goes from here, also what has arrived without an answer; and when nothing newer is missing, all that the server has. */
export function listed(qc: QueryClient, channel: number, page: Page) {
  const held = new Set(page.items.map(({ nonce }) => nonce)), thread = page.root?.id ?? null;
  drop(qc, read(qc).filter((one) => one.channel_id === channel && one.thread_id === thread && (held.has(one.nonce) || (one.failed === undefined && !page.has_newer))).map(({ nonce }) => nonce));
}

/** Nobody wants it any more, or it is in a list. */
export function drop(qc: QueryClient, nonces: (string | null)[]) {
  const known = read(qc).filter(({ nonce }) => nonces.includes(nonce));
  if (!known.length) return;
  for (const { nonce } of known) store(nonce!);
  change(qc, (all) => all.filter((one) => !known.includes(one)));
}

/** The channels that the browser keeps some of. */
export const unsentIn = () => stored().map(({ channel }) => channel);

/** Nobody may read here any more what was written in this channel. The cache has none before a channel is opened, and the browser can. */
export function dropAll(qc: QueryClient, channel: number) {
  for (const one of stored()) if (one.channel === channel) store(one.nonce);
  change(qc, (all) => all.filter((one) => one.channel_id !== channel));
}

const working = new WeakSet<QueryClient>();

/** One at a time, or a later one could overtake an earlier one. */
async function work(qc: QueryClient) {
  if (working.has(qc)) return;
  working.add(qc);
  for (let next; (next = read(qc).find(({ failed }) => failed === false)); ) {
    const { nonce, channel_id: channel, thread_id: thread, text, files } = next, late = new AbortController(), timer = setTimeout(() => late.abort(), ANSWER);
    try {
      const message = await call("message.send", { channel, thread_id: thread, text, file_ids: files.map(({ id }) => id), nonce }, late.signal);
      // When its event or a list was faster, it can be edited or deleted since. This answer does not know that.
      if (!read(qc).some((one) => one.nonce === nonce && one.failed !== undefined)) continue;
      patchLists(qc, { type: "message.created", at: message.created_at, data: { message, thread: null } });
      arrived(qc, message);
    } catch (error) {
      // Without an answer the ones behind it would not get through either.
      const refused = error instanceof ApiError && error.code !== "network";
      change(qc, (all) => all.map((one) => (one.failed === false && (one.nonce === nonce || !refused) ? { ...one, failed: true, request: numberOf(error) } : one)));
    } finally {
      clearTimeout(timer);
    }
  }
  working.delete(qc);
}
