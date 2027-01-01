import { CancelledError, type QueryClient } from "@tanstack/react-query";
import { base } from "@/lib/address";
import { isOthers, unwrite, writtenIn } from "@/lib/kept";
import { againIn, ApiError, call, COOKIE, type Schema } from "./client";
import { catchUp, listKey, type Message, patchLists, readAgain } from "./messages";
import { patchFound, SEARCH } from "./search";
import { typing, wrote } from "./typing";
import { arrived, dropAll, UNSENT, unsentIn } from "./unsent";
import { dropUploads } from "./uploads";

export type Event = Schema<"Event">;
export type Boot = Schema<"Boot">;

/** Where the cache keeps the answer of client.boot. */
export const BOOT = ["client.boot"] as const;
/** And who is in a channel, with its id behind it. */
export const MEMBERS = ["channel.list_members"] as const;
/** And the public channels, to look for one that you are not in. */
export const CHANNELS = ["channel.list"] as const;

const SILENCE = 35_000; // the server sends a ping every 15 s
const SETTLED = 30_000;

/** 1, 2, 4, 8, 16, then 30 s, each times a random 0.5 to 1 so clients do not return together. */
export const backoff = (tries: number, random = Math.random) => Math.min(30_000, 1000 * 2 ** tries) * (0.5 + random() / 2);

type Handlers = {
  event: (event: Event) => void;
  /** Up to date, and with this version of the server. Every ping. */
  live: (version: string) => void;
  /** The first ping of each connection. */
  up: () => void;
  /** Not connected. The next try is at this time. */
  lost: (retryAt: number) => void;
  /** Call client.boot, then connect again. */
  reset: () => void;
  /** `signed out` or `deactivated` */
  signedOut: (reason: string) => void;
  /** This browser has somebody else by now. */
  others: () => void;
};

/** Opens the event stream after `since` and keeps it open, until `stop`. `now` does not wait for the next try. */
export function connect(since: number, on: Handlers) {
  let seq = since, tries = 0, openedAt = Infinity, heardAt = 0;
  let asked = false; // once more, after it was signed out
  let over = false, socket: WebSocket | undefined, retry: ReturnType<typeof setTimeout> | undefined, silence: ReturnType<typeof setTimeout> | undefined;

  const drop = () => {
    clearTimeout(retry);
    clearTimeout(silence);
    const old = socket;
    socket = undefined; // its handlers stop here: a late close must not open a second connection
    old?.close();
  };
  const heard = () => {
    heardAt = Date.now();
    clearTimeout(silence);
    silence = setTimeout(lost, SILENCE);
  };
  const lost = (wait?: number) => {
    if (Date.now() - openedAt > SETTLED) tries = 0;
    openedAt = Infinity;
    drop();
    const delay = wait ?? backoff(tries++);
    on.lost(Date.now() + delay);
    retry = setTimeout(open, delay);
  };
  const open = () => {
    if (over) return;
    if (isOthers()) { stop(); return on.others(); } // the server would take this connection, as one of theirs
    drop();
    const ws = (socket = new WebSocket(`${base()}/api/v1/events?since=${seq}`));
    let first = true;
    heard(); // a connection that never opens is lost after the same time
    ws.onopen = () => { if (ws === socket) openedAt = Date.now(); };
    ws.onmessage = (message) => {
      if (ws !== socket) return;
      heard();
      asked = false;
      const event = JSON.parse(message.data as string) as Event;
      if (event.type === "reset") return restart();
      if (event.type === "ping") {
        on.live(event.data.version);
        if (first) on.up();
        first = false;
      } else if (event.seq == null || event.seq > seq) on.event(event); // else: applied before
      seq = Math.max(seq, event.seq ?? 0);
    };
    ws.onclose = ({ code, reason }) => {
      if (ws !== socket) return;
      // A passkey that was used in another tab can have changed the cookie while this one was on its way: it waits for it as a call does.
      if (code === 4401 && reason === "signed out" && !asked) { asked = true; drop(); retry = setTimeout(open, COOKIE); }
      else if (code === 4401) { stop(); on.signedOut(reason); }
      else if (code === 4400 || reason === "reset") restart();
      else lost(code === 4429 ? 30_000 : undefined);
    };
  };
  const restart = () => { stop(); on.reset(); };

  const now = () => { tries = 0; open(); };
  const offline = () => lost();
  const shown = () => { if (!document.hidden && (!socket || Date.now() - heardAt > SILENCE)) now(); };
  window.addEventListener("online", now); // the old connection may be on the old network
  window.addEventListener("offline", offline);
  document.addEventListener("visibilitychange", shown);
  const stop = () => {
    over = true;
    drop();
    window.removeEventListener("online", now);
    window.removeEventListener("offline", offline);
    document.removeEventListener("visibilitychange", shown);
  };
  open();
  return { stop, now };
}

/** With this one in it: in place of the one with its id, or at the end. What an event leaves out, such as `me`, stays. */
const put = <T extends { id: number }>(all: T[], one: T) =>
  all.some(({ id }) => id === one.id) ? all.map((old) => (old.id === one.id ? { ...old, ...one } : old)) : [...all, one];

type Place = Schema<"Membership">;

/** Whether a place is no older than the one we have. An answer can overtake the stream, and another answer. */
const fits = (place: Place, known: Place | null | undefined) =>
  !known || place.counted_to > known.counted_to || (place.counted_to === known.counted_to && place.last_read_id >= known.last_read_id);

/** The two together. Only `notify.updated` says what I hear of a channel: another answer can have been read before I changed that. */
const placed = (place: Place, known: Place | null | undefined): Place => {
  const newest = known && !fits(place, known) ? known : place;
  return known ? { ...newest, notify: known.notify } : newest;
};

/** My place in a channel once this message is there: contract.md, section 5, "Counts change in three ways only". */
function counted(place: Place, message: Message, me: number): Place {
  const { id, thread_id: thread } = message;
  if (id <= place.counted_to) return place;
  const counts = message.user_id !== me && message.deleted_at === null, forMe = counts && message.for_user_ids.includes(me), { unread_thread_ids: threads } = place;
  const more = (count: number, one: boolean) => Math.min(100, count + (one ? 1 : 0));
  return {
    ...place,
    counted_to: id,
    unread_count: more(place.unread_count, counts && thread === null),
    mention_count: more(place.mention_count, forMe),
    unread_thread_ids: forMe && thread !== null && !threads.includes(thread) ? [...threads, thread] : threads,
  };
}

/** One event on what the app started with. Pure, and the same event twice changes nothing the second time. */
export function patchBoot(boot: Boot, event: Event): Boot {
  switch (event.type) {
    case "workspace.updated":
      return { ...boot, workspace: event.data.workspace };
    case "user.created":
      return { ...boot, users: put(boot.users, event.data.user) };
    case "user.deactivated":
    case "user.updated": {
      const { user } = event.data, { me } = boot;
      return { ...boot, users: put(boot.users, user), me: user.id === me.user.id ? { ...me, user } : me };
    }
    case "channel.created":
    case "channel.updated":
    case "channel.archived":
    case "channel.unarchived":
    case "member.joined":
    case "member.left": {
      // Only your own channels are in there, and public ones that you have left since. Events say of every public one what happens to it.
      const { data: { channel }, type } = event, known = boot.channels.some(({ id }) => id === channel.id);
      const me = "user_id" in event.data && event.data.user_id === boot.me.user.id;
      if (me && type === "member.left") {
        // Nobody may still read the name of a private one here.
        if (channel.kind !== "public") return { ...boot, channels: boot.channels.filter(({ id }) => id !== channel.id) };
        return known ? { ...boot, channels: put(boot.channels, { ...channel, me: null }) } : boot;
      }
      // The server tells of a direct message only those who are in it.
      return known || (me && type === "member.joined") || (type === "channel.created" && channel.kind === "dm") ? { ...boot, channels: put(boot.channels, channel) } : boot;
    }
    case "message.created": {
      const { message } = event.data, { channel_id, id, created_at } = message;
      return { ...boot, channels: boot.channels.map((channel) => {
        if (channel.id !== channel_id) return channel;
        const last = (channel.last_message_id ?? 0) < id ? { last_message_id: id, last_message_at: created_at } : {};
        return { ...channel, ...last, ...(channel.me && { me: counted(channel.me, message, boot.me.user.id) }) };
      }) };
    }
    case "read.updated": {
      const { membership } = event.data;
      return { ...boot, channels: boot.channels.map((channel) => (channel.id === membership.channel_id ? { ...channel, me: placed(membership, channel.me) } : channel)) };
    }
    case "notify.updated": {
      const { notify, membership } = event.data;
      const channels = boot.channels.map((channel) => (membership && channel.me && channel.id === membership.channel_id ? { ...channel, me: { ...placed(membership, channel.me), notify: membership.notify } } : channel));
      return { ...boot, me: { ...boot.me, notify }, channels };
    }
    case "presence":
      return { ...boot, active_user_ids: event.data.active_user_ids };
    default:
      return boot;
  }
}

/** A channel as an answer has it, with your own place in it. For your own changes: their event says the same, before or after. */
export const putChannel = (qc: QueryClient, channel: Schema<"Channel">) =>
  qc.setQueryData<Boot>(BOOT, (boot) => {
    if (!boot) return;
    const { last_message_id = null, last_message_at = null, me: known } = boot.channels.find(({ id }) => id === channel.id) ?? {};
    // An event can have told of a newer message since the server read this.
    const newer = (last_message_id ?? 0) > (channel.last_message_id ?? 0) ? { last_message_id, last_message_at } : {};
    const place = channel.me && { me: placed(channel.me, known) };
    return { ...boot, channels: put(boot.channels, { ...channel, ...newer, ...place }) };
  });

/** Takes a private channel that you are out of off this browser: its name, its messages, its people and what you were writing there. */
export function dropChannel(qc: QueryClient, channel: number) {
  qc.setQueryData<Boot>(BOOT, (boot) => boot && { ...boot, channels: boot.channels.filter(({ id }) => id !== channel) });
  for (const queryKey of [listKey(channel), [...MEMBERS, channel]]) qc.removeQueries({ queryKey });
  void qc.resetQueries({ queryKey: SEARCH }); // who looks at the results gets them again, without those
  wipe(qc, channel);
}

function wipe(qc: QueryClient, channel: number) {
  dropAll(qc, channel);
  dropUploads(channel);
  unwrite(channel);
}

/** The same for what was written, once at the start: no page may have been open to hear that you are out. Only the server knows of which channels, for a public one that you have left keeps it. */
export async function tidy(qc: QueryClient) {
  for (const channel of new Set([...writtenIn(), ...unsentIn()])) {
    if (placeIn(qc, channel)) continue;
    await call("channel.show", { channel }).catch((error: unknown) => { if (error instanceof ApiError && error.status === 404) wipe(qc, channel); });
  }
}

const placeIn = (qc: QueryClient, channel: number) => qc.getQueryData<Boot>(BOOT)?.channels.find(({ id }) => id === channel)?.me;

/** My own place in a channel, as an answer has it. Not where I have left since. */
export function putPlace(qc: QueryClient, membership: Place) {
  if (placeIn(qc, membership.channel_id)) qc.setQueryData<Boot>(BOOT, (boot) => boot && patchBoot(boot, { type: "read.updated", at: 0, data: { membership } }));
}

/** Myself, as an answer has me. Its event says the same, before or after. */
export const putUser = (qc: QueryClient, user: Schema<"User">) =>
  qc.setQueryData<Boot>(BOOT, (boot) => boot && patchBoot(boot, { type: "user.updated", at: 0, data: { user } }));

/** What I hear of a channel, as I have just said. */
export const putLevel = (qc: QueryClient, channel: number, notify: Place["notify"]) =>
  qc.setQueryData<Boot>(BOOT, (boot) => boot && { ...boot, channels: boot.channels.map((one) => (one.id === channel && one.me ? { ...one, me: { ...one.me, notify } } : one)) });

/** Asks how much is unread in a channel, when what happened to a message does not say it. With one answer on its way already, only the next one knows of this. */
function recount(qc: QueryClient, channel: number) {
  const queryKey = ["channel.show", channel];
  void qc.cancelQueries({ queryKey });
  qc.fetchQuery({ queryKey, queryFn: ({ signal }) => call("channel.show", { channel }, signal), gcTime: 0 }).then(({ me }) => {
    const known = placeIn(qc, channel);
    if (!me || !known) return;
    if (fits(me, known)) putPlace(qc, me);
    else recount(qc, channel); // a message has come in since it was counted
  }, (error) => { // of one that a later one has cancelled too: then there is nothing to wait for
    const wait = againIn(error);
    if (wait !== undefined) setTimeout(() => { if (placeIn(qc, channel)) recount(qc, channel); }, wait);
  });
}

/** Asks how many people are in my channels: who is deactivated counts in none of them, and the event does not say in which they are. */
function recountPeople(qc: QueryClient) {
  const queryKey = [...CHANNELS, "counts"];
  void qc.cancelQueries({ queryKey });
  // shortcut: the first 1000 channels, get the next page when a workspace has more than that
  qc.fetchQuery({ queryKey, queryFn: ({ signal }) => call("channel.list", { include_archived: true, limit: 1000 }, signal), gcTime: 0 }).then(({ items }) => {
    const counts = new Map(items.map(({ id, member_count }) => [id, member_count]));
    qc.setQueryData<Boot>(BOOT, (boot) => boot && { ...boot, channels: boot.channels.map((one) => ({ ...one, member_count: counts.get(one.id) ?? one.member_count })) });
  }, (error) => {
    // Somebody has come or gone since it was asked, and that event has stopped it. After another one of these the next is on its way.
    if (error instanceof CancelledError) { if (!qc.isFetching({ queryKey })) recountPeople(qc); return; }
    const wait = againIn(error);
    if (wait !== undefined) setTimeout(() => recountPeople(qc), wait);
  });
}

/** Every change of server data that somebody else can make goes through here. */
export function applyEvent(qc: QueryClient, event: Event) {
  if (event.type === "typing") return typing(qc, event.data);
  if (event.type === "user.deactivated" || event.type === "user.updated") {
    const { user } = event.data, boot = qc.getQueryData<Boot>(BOOT), known = boot?.users.find(({ id }) => id === user.id);
    // When it is me I am out, and get no answer any more.
    if (known && user.id !== boot?.me.user.id && (known.deactivated_at === null) !== (user.deactivated_at === null)) {
      for (const queryKey of [CHANNELS, MEMBERS]) readAgain(qc, { queryKey });
      recountPeople(qc);
    }
  }
  qc.setQueryData<Boot>(BOOT, (boot) => boot && patchBoot(boot, event));
  if (event.type === "presence") return;
  patchLists(qc, event);
  const me = qc.getQueryData<Boot>(BOOT)?.me.user.id;
  if (event.type === "member.left" && event.data.user_id === me && event.data.channel.kind !== "public") return dropChannel(qc, event.data.channel.id);
  if (event.type === "message.created") {
    arrived(qc, event.data.message); // my own, before its answer
    wrote(qc, event.data.message);
  }
  if (event.type === "message.updated" || event.type === "message.deleted") {
    patchFound(qc, event.data.message);
    const { id, channel_id } = event.data.message, place = placeIn(qc, channel_id);
    if (place && id > place.last_read_id) recount(qc, channel_id);
  }
  // Read again, and not written into it: a list that is on its way may have been read before this happened.
  if (!("channel" in event.data)) return;
  readAgain(qc, { queryKey: CHANNELS });
  if (event.type === "member.joined" || event.type === "member.left") readAgain(qc, { queryKey: [...MEMBERS, event.data.channel.id] });
  if (event.type === "member.joined" && event.data.user_id === me) catchUp(qc, event.data.channel.id);
}

/** After a `reset` events can be missing. Boot first, the lists after it: a list read before boot's seq can miss a message for good. Gives the channels that you are out of since, or nothing if access ended. */
export async function startOver(qc: QueryClient) {
  const mine = qc.getQueryData<Boot>(BOOT)?.channels.filter(({ me }) => me) ?? [];
  await qc.refetchQueries({ queryKey: BOOT });
  const error = qc.getQueryState(BOOT)?.error;
  if (error instanceof ApiError && (error.status === 401 || error.status === 404)) return;
  // One of the events that are missing can have been that somebody took you out.
  const gone = qc.getQueryData(BOOT) ? mine.filter(({ id }) => !placeIn(qc, id)) : []; // without one the app's frame is gone: nobody has said anything of the channels
  for (const { id, kind } of gone) if (kind !== "public") dropChannel(qc, id);
  patchLists(qc, { type: "reset", at: Date.now(), data: {} }); // for the pages that are on their way
  // A list that nobody looks at goes: the next event in it would make it look up to date, with a hole. Nobody else has what is not sent.
  qc.removeQueries({ predicate: (query) => query.getObserversCount() === 0 && ![BOOT[0], UNSENT[0]].includes(query.queryKey[0] as never) });
  readAgain(qc, { predicate: ({ queryKey }) => queryKey[0] !== BOOT[0] });
  return gone;
}

/** Reads what could not be read without a connection, now that there is one. Never client.boot: the events since then are on it. */
export const readFailed = (qc: QueryClient) =>
  void qc.refetchQueries({ type: "active", predicate: ({ queryKey, state }) => state.status === "error" && queryKey[0] !== BOOT[0] });
