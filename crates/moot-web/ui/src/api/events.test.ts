import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { ApiError, type Schema } from "./client";
import { listKey } from "./messages";
import { TYPING } from "./typing";
import { applyEvent, backoff, BOOT, type Boot, CHANNELS, type Event, MEMBERS, putChannel, startOver } from "./events";
import { moveFiles, sendWith } from "./uploads";

const user = (id: number, name: string): Schema<"User"> => ({
  id, kind: "human", handle: name.toLowerCase(), name, role: "member", status: "", avatar_url: null, created_at: 1, deactivated_at: null,
});
const place = (channel_id: number, counted_to = 0): Schema<"Membership"> => ({
  channel_id, last_read_id: counted_to, notify: "default", unread_count: 0, mention_count: 0, unread_thread_ids: [], counted_to,
});
/** As in an event: without `me`. */
const channel = (id: number, name: string, member_count = 1): Schema<"Channel"> => ({
  id, kind: "public", name, topic: "", created_by: 1, created_at: 1, archived_at: null, member_count, member_ids: null, last_message_id: null, last_message_at: null,
});
const direct = (id: number, member_ids: number[]): Schema<"Channel"> => ({ ...channel(id, "", member_ids.length), kind: "dm", name: null, member_ids });

const sanne = user(1, "Sanne"), ben = user(2, "Ben");
const start: Boot = {
  me: { user: sanne, notify: "mentions" },
  workspace: { name: "Test", id: 1, address: "test", general_channel_id: 1, created_at: 1 },
  users: [sanne],
  channels: [{ ...channel(1, "general"), me: place(1, 5) }],
  active_user_ids: [], seq: 5, version: "1.0.0", max_message: 8000, max_upload: 1,
};

/** What the cache holds after these events. */
function after(...events: Event[]) {
  const qc = new QueryClient();
  qc.setQueryData<Boot>(BOOT, start);
  for (const event of events) applyEvent(qc, event);
  return { boot: qc.getQueryData<Boot>(BOOT)! };
}

const workspace = { ...start.workspace, name: "Stroopwafel Software" };
const joined = (channel: Schema<"Channel">, user_id: number): Event => ({ seq: 6, at: 1, type: "member.joined", data: { channel, user_id, by_user_id: user_id } });
const left = (channel: Schema<"Channel">, user_id: number): Event => ({ seq: 6, at: 1, type: "member.left", data: { channel, user_id, by_user_id: user_id } });
const changed = (type: "channel.updated" | "channel.archived" | "channel.unarchived", channel: Schema<"Channel">): Event => ({ seq: 6, at: 1, type, data: { channel } });
const read = (membership: Schema<"Membership">): Event => ({ seq: 7, at: 1, type: "read.updated", data: { membership } });

const heard = (notify: Schema<"Notify">, membership: Schema<"Membership"> | null): Event => ({ seq: 7, at: 1, type: "notify.updated", data: { notify, membership } });

const EVENTS: Record<string, { event: Event; boot: Partial<Boot> }> = {
  "a workspace with a new name": { event: { seq: 6, at: 1, type: "workspace.updated", data: { workspace } }, boot: { workspace } },
  "a new person": { event: { seq: 6, at: 1, type: "user.created", data: { user: ben } }, boot: { users: [sanne, ben] } },
  "somebody with another handle": { event: { seq: 6, at: 1, type: "user.updated", data: { user: { ...ben, handle: "benno" } } }, boot: { users: [sanne, { ...ben, handle: "benno" }] } },
  "somebody who is deactivated": { event: { seq: 6, at: 1, type: "user.deactivated", data: { user: { ...ben, deactivated_at: 9 } } }, boot: { users: [sanne, { ...ben, deactivated_at: 9 }] } },
  "me, as an admin": { event: { seq: 6, at: 1, type: "user.updated", data: { user: { ...sanne, role: "admin" } } }, boot: { users: [{ ...sanne, role: "admin" }], me: { ...start.me, user: { ...sanne, role: "admin" } } } },
  "me, with another handle": { event: { seq: 6, at: 1, type: "user.updated", data: { user: { ...sanne, handle: "maria" } } }, boot: { users: [{ ...sanne, handle: "maria" }], me: { ...start.me, user: { ...sanne, handle: "maria" } } } },
  "a channel that somebody made": { event: { seq: 6, at: 1, type: "channel.created", data: { channel: channel(2, "random") } }, boot: {} },
  "somebody who joins my channel": { event: joined(channel(1, "general", 2), 2), boot: { channels: [{ ...channel(1, "general", 2), me: place(1, 5) }] } },
  "somebody who joins another one": { event: joined(channel(2, "random", 2), 2), boot: {} },
  "me, joining": { event: joined(channel(2, "random", 2), 1), boot: { channels: [...start.channels, channel(2, "random", 2)] } },
  "my channel, with another name": { event: changed("channel.updated", channel(1, "lobby")), boot: { channels: [{ ...channel(1, "lobby"), me: place(1, 5) }] } },
  "my channel, archived": { event: changed("channel.archived", { ...channel(1, "general"), archived_at: 9 }), boot: { channels: [{ ...channel(1, "general"), archived_at: 9, me: place(1, 5) }] } },
  "my channel, brought back": { event: changed("channel.unarchived", channel(1, "general", 3)), boot: { channels: [{ ...channel(1, "general", 3), me: place(1, 5) }] } },
  "another channel, with another name": { event: changed("channel.updated", channel(2, "plans")), boot: {} },
  "somebody who leaves my channel": { event: left(channel(1, "general", 0), 2), boot: { channels: [{ ...channel(1, "general", 0), me: place(1, 5) }] } },
  "me, leaving a public one": { event: left(channel(1, "general", 0), 1), boot: { channels: [{ ...channel(1, "general", 0), me: null }] } },
  "me, leaving a private one": { event: left({ ...channel(1, "general", 0), kind: "private" }, 1), boot: { channels: [] } },
  "me, leaving one that I do not know": { event: left(channel(2, "plans"), 1), boot: {} },
  "my place in a channel": { event: read(place(1, 9)), boot: { channels: [{ ...channel(1, "general"), me: place(1, 9) }] } },
  "my place, overtaken by a newer one": { event: read(place(1, 4)), boot: {} },
  "what I hear of everything": { event: heard("all", null), boot: { me: { ...start.me, notify: "all" } } },
  "what I hear of a channel": { event: heard("mentions", { ...place(1, 5), notify: "none" }), boot: { channels: [{ ...channel(1, "general"), me: { ...place(1, 5), notify: "none" } }] } },
  "what I hear of a channel, counted before a newer message": { event: heard("mentions", { ...place(1, 4), notify: "none" }), boot: { channels: [{ ...channel(1, "general"), me: { ...place(1, 5), notify: "none" } }] } },
  "what I hear of a channel that I have left": { event: heard("mentions", { ...place(2, 5), notify: "none" }), boot: {} },
  "a direct message that somebody opened with me": { event: { seq: 6, at: 1, type: "channel.created", data: { channel: direct(3, [1, 2]) } }, boot: { channels: [...start.channels, direct(3, [1, 2])] } },
  "who is there": { event: { at: 1, type: "presence", data: { active_user_ids: [2] } }, boot: { active_user_ids: [2] } },
  "a type that nobody knows": { event: { seq: 6, at: 1, type: "moon.landed", data: {} } as unknown as Event, boot: {} },
};

test.each(Object.entries(EVENTS))("%s, once and twice", (_, { event, boot }) => {
  expect(after(event).boot).toEqual({ ...start, ...boot });
  expect(after(event, event)).toEqual(after(event));
});

test("who is typing, once and twice, until 5 seconds after the last sign or until the message is there", () => {
  vi.useFakeTimers();
  const qc = new QueryClient(), typing = (channel_id: number, user_id: number) => applyEvent(qc, { at: 1, type: "typing", data: { channel_id, user_id } });
  const who = () => qc.getQueryData<{ channel_id: number; user_id: number }[]>(TYPING)!.map(({ channel_id, user_id }) => [channel_id, user_id]);
  qc.setQueryData<Boot>(BOOT, start);
  typing(1, 2);
  expect(who()).toEqual([[1, 2]]);
  typing(1, 2);
  expect(who()).toEqual([[1, 2]]);
  expect(qc.getQueryData(BOOT)).toEqual(start);
  typing(1, 3);
  typing(4, 2);
  vi.advanceTimersByTime(3000);
  typing(1, 2); // a later sign: they keep their place
  expect(who()).toEqual([[1, 2], [1, 3], [4, 2]]);
  vi.advanceTimersByTime(2000);
  expect(who()).toEqual([[1, 2]]);
  vi.advanceTimersByTime(2999);
  expect(who()).toEqual([[1, 2]]);
  vi.advanceTimersByTime(1);
  expect(who()).toEqual([]);

  // A message ends it at once: of who wrote it, there.
  typing(1, 2);
  typing(1, 3);
  typing(4, 2);
  const message = { type: "message.created", seq: 6, at: 1, data: { message: { id: 6, channel_id: 1, user_id: 2, thread_id: null, created_at: 60 }, thread: null } } as Event;
  applyEvent(qc, message);
  expect(who()).toEqual([[1, 3], [4, 2]]);
  applyEvent(qc, message);
  expect(who()).toEqual([[1, 3], [4, 2]]);
  vi.useRealTimers();
});

test("a channel is mine with its place once both events are there", () => {
  const { boot } = after(joined(channel(2, "random", 2), 1), read(place(2)));
  expect(boot.channels[1]).toEqual({ ...channel(2, "random", 2), me: place(2) });
});

test("what I do myself shows the same by the answer and by the event, in either order", () => {
  const answer = { ...channel(2, "plans"), me: place(2) }, events = [joined(channel(2, "plans"), 1), read(place(2))];
  const qc = new QueryClient();
  qc.setQueryData<Boot>(BOOT, start);
  const plans = () => qc.getQueryData<Boot>(BOOT)!.channels[1];
  putChannel(qc, answer);
  expect(plans()).toEqual(answer);
  for (const event of events) applyEvent(qc, event);
  expect(plans()).toEqual(answer);
  putChannel(qc, answer);
  expect(plans()).toEqual(answer);
});

test("an answer that was read before a message does not take it back", () => {
  const qc = new QueryClient(), answer = { ...channel(1, "general"), me: place(1, 5), last_message_id: 5, last_message_at: 50 };
  qc.setQueryData<Boot>(BOOT, start);
  const last = () => { const { name, last_message_id, last_message_at } = qc.getQueryData<Boot>(BOOT)!.channels[0]!; return [name, last_message_id, last_message_at]; };
  putChannel(qc, answer);
  expect(last()).toEqual(["general", 5, 50]);
  applyEvent(qc, { seq: 6, at: 1, type: "message.created", data: { message: { id: 6, channel_id: 1, thread_id: null, created_at: 60 }, thread: null } } as Event);
  putChannel(qc, { ...answer, name: "lobby" });
  expect(last()).toEqual(["lobby", 6, 60]);
  putChannel(qc, { ...answer, last_message_id: 7, last_message_at: 70 });
  expect(last()).toEqual(["general", 7, 70]);
});

test("who joins a channel has the list of its people read again, and no other list", () => {
  const qc = new QueryClient(), lists = [[...MEMBERS, 1], [...MEMBERS, 2]];
  for (const list of lists) qc.setQueryData(list, { items: [] });
  applyEvent(qc, EVENTS["a new person"]!.event);
  const old = () => lists.map((list) => qc.getQueryState(list)?.isInvalidated);
  expect(old()).toEqual([false, false]);
  applyEvent(qc, EVENTS["somebody who joins my channel"]!.event);
  expect(old()).toEqual([true, false]);
  applyEvent(qc, left(channel(2, "random"), 2));
  expect(old()).toEqual([true, true]);
});

test("who is deactivated or let in again counts in my channels as the server says, also when somebody joins meanwhile", async () => {
  const gone = { ...ben, deactivated_at: 9 }, qc = new QueryClient(), answers: ((count: number) => void)[] = [];
  vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>((answer) => {
    answers.push((count) => answer(Response.json({ items: [channel(1, "general", count)], count: 1, next_cursor: null })));
  })));
  const count = () => qc.getQueryData<Boot>(BOOT)!.channels[0]!.member_count, asked = (times: number) => vi.waitFor(() => expect(answers.length).toBe(times));
  qc.setQueryData<Boot>(BOOT, { ...start, users: [sanne, ben], channels: [{ ...channel(1, "general", 2), me: place(1, 5) }] });
  qc.setQueryData([...MEMBERS, 1], { items: [] });
  const out: Event = { seq: 6, at: 1, type: "user.deactivated", data: { user: gone } };
  applyEvent(qc, out);
  expect(qc.getQueryState([...MEMBERS, 1])?.isInvalidated).toBe(true);
  await asked(1);
  answers[0]!(1);
  await vi.waitFor(() => expect(count()).toBe(1));
  expect(qc.getQueryData<Boot>(BOOT)!.channels[0]!.me).toEqual(place(1, 5));

  // The same once more, and another handle: nobody comes or goes by that.
  applyEvent(qc, out);
  applyEvent(qc, { seq: 7, at: 1, type: "user.updated", data: { user: { ...gone, handle: "benno" } } });
  await new Promise((done) => setTimeout(done));
  expect(answers.length).toBe(1);

  // The second answer was read before somebody joined, so it is not taken.
  applyEvent(qc, { seq: 8, at: 1, type: "user.updated", data: { user: ben } });
  await asked(2);
  applyEvent(qc, { ...joined(channel(1, "general", 3), 3), seq: 9 });
  await asked(3);
  answers[1]!(2);
  answers[2]!(3);
  await vi.waitFor(() => expect(qc.isFetching()).toBe(0));
  expect(count()).toBe(3);
  vi.unstubAllGlobals();
});

test("who is out of a private channel keeps nothing of it, and who is out of a public one keeps what they can still read", () => {
  for (const [kind, rest] of [["private", [false, true]], ["public", [true, true]]] as const) {
    const qc = new QueryClient(), of = (id: number) => [listKey(id), [...MEMBERS, id]];
    qc.setQueryData<Boot>(BOOT, start);
    for (const key of [...of(1), ...of(2)]) qc.setQueryData(key, { items: [] });
    for (const id of [1, 2]) moveFiles("draft.9", `draft.${id}`, [{ id, name: "plan.pdf" } as Schema<"File">]); // on a message that is being written
    applyEvent(qc, left({ ...channel(1, "general"), kind }, 2)); // somebody else
    expect(of(1).every((key) => qc.getQueryData(key)), kind).toBe(true);
    applyEvent(qc, left({ ...channel(1, "general"), kind }, 1));
    expect([1, 2].map((id) => of(id).every((key) => qc.getQueryData(key))), kind).toEqual(rest);
    const files: boolean[] = [];
    for (const id of [1, 2]) sendWith(`draft.${id}`, (all) => files.push(all.length > 0));
    expect(files, kind).toEqual(rest);
  }
});

test("who was taken out of a private channel while events were missed keeps nothing of it either", async () => {
  const qc = new QueryClient(), boot: Boot = { ...start, channels: [{ ...channel(1, "general"), kind: "private", me: place(1) }] };
  let now = boot;
  qc.setQueryDefaults(BOOT, { queryFn: () => now });
  qc.setQueryData<Boot>(BOOT, boot);
  qc.setQueryData(listKey(1), { items: [] });
  new QueryObserver(qc, { queryKey: listKey(1), enabled: false }).subscribe(() => {}); // it is on the page: one that nobody looks at goes anyway
  expect(await startOver(qc)).toEqual([]);
  expect(qc.getQueryData(listKey(1))).toBeDefined();
  now = { ...boot, channels: [] };
  expect((await startOver(qc))?.map(({ name }) => name)).toEqual(["general"]);
  expect(qc.getQueryData(listKey(1))).toBeUndefined();
});

test.each([401, 404])("a boot refused with %i neither reads nor drops lists", async (status) => {
  const qc = new QueryClient();
  qc.setQueryDefaults(BOOT, { queryFn: () => { throw new ApiError(status); }, retry: false });
  qc.setQueryData(BOOT, start);
  const cached = { items: [] }, read = vi.fn(() => cached);
  qc.setQueryData(listKey(1), cached);
  const list = new QueryObserver(qc, { queryKey: listKey(1), queryFn: read, staleTime: Infinity });
  const stop = list.subscribe(() => {});
  qc.setQueryData(CHANNELS, []);
  try {
    const gone = await startOver(qc);
    expect(qc.getQueryState(BOOT)?.error).toMatchObject({ status });
    expect(read).not.toHaveBeenCalled();
    expect(qc.getQueryData(listKey(1))).toBe(cached);
    expect(qc.getQueryState(listKey(1))?.isInvalidated).toBe(false);
    expect(gone).toBeUndefined();
    expect(qc.getQueryData(CHANNELS)).toEqual([]);
  } finally { stop(); }
});

test("the list of all channels is read again when one of them changes", () => {
  for (const [name, again] of [["a channel that somebody made", true], ["another channel, with another name", true], ["somebody who joins my channel", true], ["a new person", false]] as const) {
    const qc = new QueryClient();
    qc.setQueryData(CHANNELS, []);
    applyEvent(qc, EVENTS[name]!.event);
    expect(qc.getQueryState(CHANNELS)?.isInvalidated, name).toBe(again);
  }
});

test("an event before anything is loaded is no fault", () => {
  const qc = new QueryClient();
  applyEvent(qc, EVENTS["a workspace with a new name"]!.event);
  expect(qc.getQueryData(BOOT)).toBeUndefined();
});

test("tries come further apart, and never all at the same time", () => {
  expect([0, 1, 2, 3, 4, 5, 20].map((tries) => backoff(tries, () => 1))).toEqual([1000, 2000, 4000, 8000, 16_000, 30_000, 30_000]);
  expect(backoff(0, () => 0)).toBe(500);
});

/* Counts change in three ways only: contract.md, section 5. */

const said = (id: number, more: Partial<Schema<"Message">> = {}): Schema<"Message"> => ({
  id, channel_id: 1, user_id: 2, text: `number ${id}`, thread_id: null, nonce: null, created_at: id, edited_at: null, deleted_at: null,
  reply_count: 0, last_reply_at: null, reply_user_ids: [], reactions: [], named_user_ids: [], for_user_ids: [], files: [], ...more,
});
const created = (message: Schema<"Message">): Event => ({ seq: 100 + message.id, at: 1, type: "message.created", data: { message, thread: null } });
const mine = ({ boot }: { boot: Boot }) => boot.channels[0]!.me!;

test.each<[string, Partial<Schema<"Message">>, Partial<Schema<"Membership">>]>([
  ["by somebody else", {}, { unread_count: 1 }],
  ["for me", { for_user_ids: [1] }, { unread_count: 1, mention_count: 1 }],
  ["for somebody else", { for_user_ids: [2] }, { unread_count: 1 }],
  ["of my own", { user_id: 1, for_user_ids: [1] }, {}],
  ["that is deleted by now", { deleted_at: 9, for_user_ids: [1] }, {}],
  ["in a thread", { thread_id: 3 }, {}],
  ["in a thread, for me", { thread_id: 3, for_user_ids: [1] }, { mention_count: 1, unread_thread_ids: [3] }],
])("a message %s counts once, whether its event or an answer that has counted it comes first", (_, more, counts) => {
  const event = created(said(6, more)), now = { ...place(1, 5), counted_to: 6, ...counts };
  expect(mine(after(event))).toEqual(now);
  expect(mine(after(event, event))).toEqual(now);
  expect(mine(after(event, read(now)))).toEqual(now);
  expect(mine(after(read(now), event))).toEqual(now);
});

test("both counts stop at 100, and a thread is named once", () => {
  const all = Array.from({ length: 120 }, (_, n) => created(said(6 + n, { thread_id: n % 2 ? 3 : null, for_user_ids: [1] })));
  expect(mine(after(...all))).toEqual({ ...place(1, 5), counted_to: 125, unread_count: 60, mention_count: 100, unread_thread_ids: [3] });
  expect(mine(after(...Array.from({ length: 120 }, (_, n) => created(said(6 + n)))))).toEqual({ ...place(1, 5), counted_to: 125, unread_count: 100 });
});

test("only its own event says what I hear of a channel", () => {
  const none = { ...place(1, 5), notify: "none" as const };
  // A read mark that was set in between, and an answer from before.
  expect(mine(after(heard("mentions", none), read(place(1, 6))))).toEqual({ ...place(1, 6), notify: "none" });
  expect(mine(after(heard("mentions", none), heard("mentions", place(1, 5))))).toEqual(place(1, 5));
  const qc = new QueryClient();
  qc.setQueryData<Boot>(BOOT, start);
  applyEvent(qc, heard("mentions", none));
  putChannel(qc, { ...channel(1, "lobby"), me: place(1, 6) });
  expect(qc.getQueryData<Boot>(BOOT)!.channels[0]!.me).toEqual({ ...place(1, 6), notify: "none" });
});

test("a read mark clears what is before it, and one that is overtaken changes nothing", () => {
  const read6 = read({ ...place(1, 6), last_read_id: 6 }), read7 = read({ ...place(1, 7), last_read_id: 7 });
  expect(mine(after(created(said(6)), read6))).toEqual(place(1, 6));
  expect(mine(after(created(said(6)), read6, created(said(7))))).toMatchObject({ last_read_id: 6, unread_count: 1, counted_to: 7 });
  expect(mine(after(created(said(6)), created(said(7)), read7, read6))).toEqual(place(1, 7));
  // Two marks that were counted at the same time: the one that is further is the later one.
  const both = read({ ...place(1, 7), last_read_id: 6, unread_count: 1 });
  expect(mine(after(read7, both))).toEqual(place(1, 7));
  expect(mine(after(both, read7))).toEqual(place(1, 7));
});

test("an answer about a channel does not take a newer count back", () => {
  const qc = new QueryClient();
  qc.setQueryData<Boot>(BOOT, start);
  applyEvent(qc, created(said(6)));
  putChannel(qc, { ...channel(1, "lobby"), me: place(1, 5) });
  expect(qc.getQueryData<Boot>(BOOT)!.channels[0]).toMatchObject({ name: "lobby", me: { counted_to: 6, unread_count: 1 } });
});

test("a change to an unread message has the channel counted again, until the count knows of all of them", async () => {
  const asked: string[] = [], answers: ((me: Schema<"Membership">) => void)[] = [];
  vi.stubGlobal("fetch", async (url: string) => {
    asked.push(url);
    const me = await new Promise<Schema<"Membership">>((then) => answers.push(then));
    return Response.json({ ...channel(1, "general"), me });
  });
  const qc = new QueryClient(), unread = () => qc.getQueryData<Boot>(BOOT)!.channels[0]!.me!.unread_count;
  const gone = (id: number): Event => ({ seq: 200 + id, at: 1, type: "message.deleted", data: { message: said(id, { deleted_at: 9 }), thread: null } });
  qc.setQueryData<Boot>(BOOT, start);
  applyEvent(qc, gone(5)); // read already
  expect(asked).toEqual([]);
  for (const id of [6, 7]) applyEvent(qc, created(said(id)));
  applyEvent(qc, gone(6));
  await vi.waitFor(() => expect(answers).toHaveLength(1));
  expect(asked).toEqual(["/test/api/v1/channel.show"]);
  // One more comes in before the answer does: that is about the time before it.
  applyEvent(qc, created(said(8)));
  answers[0]!({ ...place(1, 5), counted_to: 7, unread_count: 1 });
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  expect(unread()).toBe(3);
  answers[1]!({ ...place(1, 5), counted_to: 8, unread_count: 2 });
  await vi.waitFor(() => expect(unread()).toBe(2));
  vi.unstubAllGlobals();
});

test("a count that does not come is asked for again, and one that is refused is not", async () => {
  vi.useFakeTimers();
  const statuses = [503, 429, 403];
  let asked = 0;
  vi.stubGlobal("fetch", async () => Response.json({}, { status: statuses[asked++]! }));
  const qc = new QueryClient();
  qc.setQueryData<Boot>(BOOT, start);
  applyEvent(qc, created(said(6)));
  applyEvent(qc, { seq: 206, at: 1, type: "message.deleted", data: { message: said(6, { deleted_at: 9 }), thread: null } });
  for (const times of [1, 2, 3, 3]) {
    await vi.advanceTimersByTimeAsync(100);
    expect(asked).toBe(times);
    await vi.advanceTimersByTimeAsync(3000);
  }
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
