import { CancelledError, type QueryClient, type QueryFilters } from "@tanstack/react-query";
import { ApiError, call, type Schema } from "./client";
import type { Event } from "./events";

export type Message = Schema<"Message">;
/** One run of the messages of a channel, oldest first. With a `root`: of the replies to that one. */
export type Page = Schema<"MessagePage"> & {
  /** What came in while newer messages are missing between it and this run. */
  beyond?: Message[];
  /** Events can have told of too little since it was read, so messages can be missing in it. Until it is read again. */
  behind?: true;
};

type State = NonNullable<Extract<Event, { type: "message.created" }>["data"]["thread"]>;

/** Where the cache keeps the messages of a channel, or those of a thread in it. The first one is the start of the others: `exact`. */
export const listKey = (channel: number, thread?: number) => (thread === undefined ? ["message.list", channel] as const : ["message.list", channel, thread] as const);

const shown = (m: Message) => m.deleted_at === null || m.reply_count > 0;
const at = (m: Message) => m.deleted_at ?? m.edited_at ?? 0;
const find = (page: Page, id: number) => [...page.items, ...(page.beyond ?? [])].find((m) => m.id === id);
/** Whether the page knows more than what comes: a change that is newer, or that the message is gone. */
const isLate = (message: Message, known: Message) => known.deleted_at !== null || (message.deleted_at === null && at(message) < at(known));

/** Makes the page hold this message: in place of the one with its id, or of the pending one with its nonce. What comes late changes nothing. */
export function put(page: Page, message: Message): Page {
  const old = find(page, message.id);
  if (old && isLate(message, old)) return page;
  const same = (m: Message) => m.id === message.id || (m.nonce !== null && m.nonce === message.nonce && m.user_id === message.user_id);
  const rest = page.items.filter((m) => !same(m)), known = rest.length < page.items.length;
  const first = page.items[0], last = page.items.at(-1);
  // A message outside what is loaded arrives when the reader scrolls there.
  if (!known && page.has_older && first && message.id < first.id) return page;
  if (!known && page.has_newer && (!last || message.id > last.id)) {
    return { ...page, beyond: [...(page.beyond ?? []).filter((m) => !same(m)), ...(shown(message) ? [message] : [])] };
  }
  if (!shown(message)) return known ? { ...page, items: rest } : page;
  // By id, not at the end: the answer to my own message can overtake somebody else's event.
  return { ...page, items: rest.toSpliced(rest.findLastIndex((m) => m.id < message.id) + 1, 0, message) };
}

/** Makes the page hold this message as it is now, when it holds it at all. An older change that comes late changes nothing. */
export function change(page: Page, message: Message): Page {
  const old = find(page, message.id);
  if (!old || isLate(message, old)) return page;
  const now = (all: Message[]) => all.flatMap((m) => (m.id !== message.id ? [m] : shown(message) ? [message] : []));
  return { ...page, items: now(page.items), ...(page.beyond && { beyond: now(page.beyond) }) };
}

/** What a root shows of its thread. */
const withThread = (root: Message, { reply_count, last_reply_at, reply_user_ids }: State): Message =>
  root.reply_count === reply_count && root.last_reply_at === last_reply_at && String(root.reply_user_ids) === String(reply_user_ids) ? root : { ...root, reply_count, last_reply_at, reply_user_ids };

/** The page with its root as a reply has left it. One that was deleted goes with its last reply. */
function count(page: Page, state: State): Page {
  const old = find(page, state.id), now = old && withThread(old, state);
  if (!now || now === old) return page;
  const put = (all: Message[]) => all.flatMap((m) => (m !== old ? [m] : shown(now) ? [now] : []));
  return { ...page, items: put(page.items), ...(page.beyond && { beyond: put(page.beyond) }) };
}

type Reacted = Extract<Event, { type: "reaction.added" | "reaction.removed" }>;
const aboutReaction = (event: Event): event is Reacted => event.type === "reaction.added" || event.type === "reaction.removed";

/** A message with a reaction, or without it. */
function reacted(message: Message, { type, data: { message_id, emoji, user_id } }: Reacted): Message {
  if (message.id !== message_id) return message;
  const on = type === "reaction.added", old = message.reactions.find((one) => one.emoji === emoji);
  if ((old?.user_ids.includes(user_id) ?? false) === on) return message;
  if (!old) return { ...message, reactions: [...message.reactions, { emoji, user_ids: [user_id] }] };
  const user_ids = on ? [...old.user_ids, user_id] : old.user_ids.filter((id) => id !== user_id);
  return { ...message, reactions: message.reactions.map((one) => (one === old ? { emoji, user_ids } : one)).filter((one) => one.user_ids.length > 0) };
}

/** My own reactions that are on their way, by `reactionKey`, and whether the last event has it there. What I want shows already, and their events say what I wanted before. */
export const reacting = new Map<string, boolean | undefined>();
export const reactionKey = ({ message_id, emoji, user_id }: Reacted["data"]) => `${message_id} ${user_id} ${emoji}`;

/** A reaction in every list that has its message: that of the channel, and of the thread. */
export const patchReaction = (qc: QueryClient, event: Reacted) =>
  qc.setQueriesData<Page>({ queryKey: listKey(event.data.channel_id) }, (page) => page && patchPage(page, event));

// The last events. A page that the server read before an event can arrive after it.
const recent: Event[] = [];

/** One event on one page. Pure, and the same event twice changes nothing the second time. */
export function patchPage(page: Page, event: Event): Page {
  if (aboutReaction(event)) {
    const { message_id: id } = event.data;
    if (!find(page, id) && page.root?.id !== id) return page;
    const on = (message: Message) => reacted(message, event);
    return { ...page, items: page.items.map(on), root: page.root && on(page.root), ...(page.beyond && { beyond: page.beyond.map(on) }) };
  }
  if (!aboutMessage(event)) return page;
  const { root } = page, { message, thread } = event.data;
  // One of mine can have gone with the answer, while the reply that keeps it was still on its way. What is after the end the reader gets there.
  const stays = event.type === "message.deleted" && shown(message) && !(page.has_newer && message.id > (page.items.at(-1)?.id ?? 0));
  const lay = event.type === "message.created" || stays ? put : change;
  if (!root) return message.thread_id === null ? lay(page, message) : thread ? count(page, thread) : page;
  if (message.id === root.id) return isLate(message, root) ? page : { ...page, root: message };
  if (message.thread_id !== root.id) return page;
  const next = lay(page, message), now = thread ? withThread(root, thread) : root;
  return now === root ? next : { ...next, root: now };
}

type AboutMessage = Extract<Event, { type: "message.created" | "message.updated" | "message.deleted" }>;
const aboutMessage = (event: Event): event is AboutMessage => event.type === "message.created" || event.type === "message.updated" || event.type === "message.deleted";

/** The channel, and the thread that the message is in or starts. */
function onLists(qc: QueryClient, { channel_id, id, thread_id }: Message, patch: (page: Page) => Page) {
  for (const queryKey of [listKey(channel_id), listKey(channel_id, thread_id ?? id)]) qc.setQueryData<Page>(queryKey, (page) => page && patch(page));
}

/** What the server has answered to my own change. Its event says the same, but not in a channel that I only look at. After the event it says nothing new, and does not know who has reacted since. That it is gone always counts: its time can be that of a clock that is behind. The thread stays as it is known here: a reply can have overtaken the answer. */
export const changed = (qc: QueryClient, message: Message) => onLists(qc, message, (page) => {
  const known = page.root?.id === message.id ? page.root : find(page, message.id);
  return known && (message.deleted_at !== null || at(known) < at(message)) ? patchPage(page, { type: "message.updated", at: 0, data: { message: withThread(message, known), thread: null } }) : page;
});

/** The same for a file of a message that I have deleted. When it was all that there was, the message is gone with it. */
export const withoutFile = (qc: QueryClient, message: Message, file: number) => onLists(qc, message, (page) => {
  const known = page.root?.id === message.id ? page.root : find(page, message.id);
  if (!known?.files.some(({ id }) => id === file)) return page;
  const files = known.files.filter(({ id }) => id !== file), gone = files.length === 0 && known.text === "";
  return patchPage(page, { type: "message.updated", at: 0, data: { message: { ...known, files, ...(gone && { deleted_at: Date.now() }) }, thread: null } });
});

/** An event about messages, on every list that it is for. */
export function patchLists(qc: QueryClient, event: Event) {
  recent.push(event);
  if (recent.length > 1000) recent.shift();
  // In the page itself: that the query is out of date is forgotten with the next event that changes it.
  if (event.type === "reset") qc.setQueriesData<Page>({ queryKey: [listKey(0)[0]] }, (page) => page && { ...page, behind: true });
  if (aboutMessage(event)) onLists(qc, event.data.message, (page) => patchPage(page, event));
  if (aboutReaction(event)) {
    const key = reactionKey(event.data);
    if (reacting.has(key)) reacting.set(key, event.type === "reaction.added");
    else patchReaction(qc, event);
  }
}

/** Events can have told of too little before this one: in the channel that somebody joins, and anywhere after a reset. */
const gap = (event: Event, channel: number) => event.type === "reset" || (event.type === "member.joined" && event.data.channel.id === channel);

type Where = { thread_id?: number; before?: number; after?: number; around?: number; limit?: number };

export const readPage = (channel: number, where: Where = {}, signal?: AbortSignal) =>
  upToDate(channel, () => call("message.list", { channel, limit: 50, ...where }, signal));

/** Reads all that is loaded once more, for somebody who is somewhere in the middle of it. */
export const readRun = (channel: number, { items, root }: Page, signal?: AbortSignal) => upToDate(channel, async () => {
  const next = (after: number) => call("message.list", { channel, thread_id: root?.id, limit: 200, after }, signal), end = items.at(-1)?.id ?? 0;
  let run = await next((items[0]?.id ?? 1) - 1);
  for (let last; run.has_newer && (last = run.items.at(-1)) && last.id < end; ) {
    const more = await next(last.id);
    run = { ...more, items: [...run.items, ...more.items], has_older: run.has_older };
  }
  return run;
});

/** Reads messages, and lays the events on them that came in while they were on their way. With a gap among them it reads once more. */
async function upToDate(channel: number, read: () => Promise<Page>): Promise<Page> {
  const last = recent.at(-1);
  let page = await read();
  const since = recent.slice(last ? recent.indexOf(last) + 1 : 0);
  if (since.some((event) => gap(event, channel))) return upToDate(channel, read);
  for (const event of since) {
    if (aboutMessage(event) ? event.data.message.channel_id === channel : aboutReaction(event) && event.data.channel_id === channel) page = patchPage(page, event);
  }
  return page;
}

/** Puts the messages before the first one on top of what is cached when they arrive, not when they were asked for. */
export async function loadOlder(qc: QueryClient, channel: number, signal?: AbortSignal, thread?: number) {
  const key = listKey(channel, thread), first = qc.getQueryData<Page>(key)?.items[0];
  if (!first) return;
  const older = await readPage(channel, { thread_id: thread, before: first.id }, signal), before = older.items.filter((m) => m.id < first.id);
  qc.setQueryData<Page>(key, (page) => page && (page.items[0]?.id === first.id ? { ...page, items: [...before, ...page.items], has_older: older.has_older } : page));
}

/** The same with the messages after the last one, at the end. False when that one is gone meanwhile: then they have no place, and nothing is put. */
export async function loadNewer(qc: QueryClient, channel: number, signal?: AbortSignal, thread?: number) {
  const key = listKey(channel, thread), known = qc.getQueryData<Page>(key);
  if (!known) return false;
  const last = known.items.at(-1)?.id ?? 0, newer = await readPage(channel, { thread_id: thread, after: last }, signal);
  // Up to here nothing is missing. What events have told of after that waits until the messages before it are there.
  const end = newer.has_newer ? (newer.items.at(-1)?.id ?? last) : Infinity;
  const page = qc.getQueryData<Page>(key);
  if (!page || (last > 0 && !page.items.some((m) => m.id === last))) return false;
  const read = new Set(newer.items.map((m) => m.id));
  const told = [...page.items, ...(page.beyond ?? [])].filter((m) => m.id > last && !read.has(m.id));
  const items = [...page.items.filter((m) => m.id <= last), ...newer.items, ...told.filter((m) => m.id < end)].sort((a, b) => a.id - b.id);
  qc.setQueryData<Page>(key, { ...page, items, has_newer: newer.has_newer, beyond: told.filter((m) => m.id > end) });
  return true;
}

/** Reads lists again that can be out of date. One that is on its way starts over: TanStack alone does that only when there is an older answer. */
export function readAgain(qc: QueryClient, which: QueryFilters) {
  void qc.cancelQueries(which);
  void qc.invalidateQueries(which);
}

/** Reads what is loaded once more, for what no event has told of it: an edit, a reaction, that a message is gone. */
async function refresh(qc: QueryClient, channel: number, loaded: Page, thread?: number) {
  if (!loaded.items.length && !loaded.root) return;
  const from = loaded.items[0]?.id ?? Infinity, to = loaded.items.at(-1)?.id ?? 0;
  const read = await readRun(channel, loaded), now = new Map([...read.items, ...(read.root ? [read.root] : [])].map((m) => [m.id, m]));
  const newest = (m: Message, read: Message) => (isLate(read, m) ? m : read);
  // Only what is still there: one that I have deleted meanwhile does not come back.
  const fresh = (m: Message) => {
    if (m.id < from || m.id > to) return [m];
    const read = now.get(m.id);
    return !read ? [] : [newest(m, read)];
  };
  qc.setQueryData<Page>(listKey(channel, thread), (page) => page && { ...page, items: page.items.flatMap(fresh), root: page.root && newest(page.root, now.get(page.root.id) ?? page.root) });
}

/** For when something can have happened that no event has told of: reads what is loaded again, and on after the last one that is there. */
export async function lookAgain(qc: QueryClient, channel: number, thread?: number) {
  const queryKey = listKey(channel, thread), exact = true;
  const page = qc.getQueryData<Page>(queryKey);
  if (!page || qc.isFetching({ queryKey, exact })) return readAgain(qc, { queryKey, exact });
  try {
    // With newer ones missing the reader gets there by loadNewer or a jump, and readPage sees to one that is on its way.
    if (!page.has_newer) {
      const found = await loadNewer(qc, channel, undefined, thread).catch(() => {
        // The list does it, as soon as somebody reads there.
        qc.setQueryData<Page>(queryKey, (page) => page && { ...page, has_newer: true });
        return true;
      });
      if (!found) return readAgain(qc, { queryKey, exact });
    }
    // After it and not beside it: this can take away the last message, which loadNewer reads on from.
    await refresh(qc, channel, page, thread);
  } catch {
    // The list does it now, or once there is a connection.
    readAgain(qc, { queryKey, exact });
  }
}

/**
 * For who has joined a channel. From now on the events tell of each message there, and not of what happened since its messages and
 * its threads were read. The next event makes a list look up to date, so what is missing before it has to come whatever the reader does.
 */
export function catchUp(qc: QueryClient, channel: number) {
  // What nobody looks at is read when somebody does.
  qc.removeQueries({ queryKey: listKey(channel), type: "inactive" });
  for (const [queryKey, page] of qc.getQueriesData<Page>({ queryKey: listKey(channel) })) {
    const which = { queryKey, exact: true };
    if (!page) { readAgain(qc, which); continue; } // when they leave before that is there, there is no list
    void qc.cancelQueries(which);
    // Without the `signal`: TanStack stops a read that takes it as soon as nobody looks at the list.
    qc.fetchQuery({ queryKey, queryFn: () => readRun(channel, qc.getQueryData<Page>(queryKey) ?? page) }).catch((error: unknown) => {
      if (error instanceof CancelledError || (error instanceof ApiError && error.code === "not_found")) return; // it is read by somebody else, or gone
      qc.removeQueries({ ...which, type: "inactive" });
      // Who is still there gets it as they get any newer messages. What events have told of waits until the messages before it are there.
      const last = page.items.at(-1)?.id ?? 0;
      qc.setQueryData<Page>(queryKey, (now) => now && { ...now, items: now.items.filter((m) => m.id <= last), has_newer: true, beyond: [...now.items.filter((m) => m.id > last), ...(now.beyond ?? [])] });
    });
  }
}
