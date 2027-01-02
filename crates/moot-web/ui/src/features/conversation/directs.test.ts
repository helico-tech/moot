import { expect, test } from "vitest";
import type { Boot } from "@/api/events";
import { type Channel, conversations, directs, forYou, nameOf, nextUnread, stateOf } from "./channels";

const place = (mention_count = 0) => ({ channel_id: 1, last_read_id: 0, notify: "default", unread_count: mention_count, mention_count, unread_thread_ids: [], counted_to: 0 });
const dm = (id: number, member_ids: number[], more: Partial<Channel> = {}): Channel => ({
  id, kind: "dm", name: null, topic: "", created_by: 1, created_at: id, archived_at: null, member_count: member_ids.length, member_ids, last_message_id: null, last_message_at: null, me: place(), ...more,
});
const boot = (...channels: Channel[]) => ({ me: { user: { id: 1 }, notify: "mentions" }, users: [[1, "Sanne"], [2, "Daan"], [3, "Priya"]].map(([id, name]) => ({ id, name })), channels }) as unknown as Boot;

test("a direct message is called after the others in it, and the notes to oneself say so", () => {
  const all = [dm(1, [1, 2]), dm(2, [1, 2, 3]), dm(3, [1]), dm(4, [], { kind: "public", name: "general", member_ids: null })];
  expect(all.map((one) => nameOf(one, boot()))).toEqual(["Daan", "Daan, Priya", "Sanne (you)", "#general"]);
});

test("they stand by their newest message, and an empty one only for who made it", () => {
  const said = dm(1, [1, 2], { last_message_id: 9, last_message_at: 90, me: place(2) }), mine = dm(50, [1, 3]), theirs = dm(60, [1, 2, 3], { created_by: 2 }), general = dm(5, [], { kind: "public", name: "general", me: place(1) });
  const all = boot(mine, theirs, said, general), ids = (from: Channel[]) => from.map(({ id }) => id);
  expect(ids(directs(all))).toEqual([1, 50]);
  expect(ids(directs(all, "60"))).toEqual([1, 60, 50]); // while one looks at it
  expect(ids(conversations(all))).toEqual([5, 1, 50]);
  expect([forYou(all), forYou(all, 1)]).toEqual([3, 1]);
});

test("one of which I hear nothing says nothing, and its own level comes before mine", () => {
  const at = (id: number, notify: "all" | "mentions" | "none" | "default") => dm(id, [1, 2], { last_message_id: 10 - id, last_message_at: 10 - id, me: { ...place(id), notify } });
  const all = [at(1, "default"), at(2, "none"), at(3, "all")], mine = boot(...all), quiet = { ...mine, me: { ...mine.me, notify: "none" as const } };
  expect(all.map((one) => stateOf(one, mine))).toEqual(["unread", "quiet", "unread"]);
  expect(all.map((one) => stateOf(one, quiet))).toEqual(["quiet", "quiet", "unread"]);
  expect([forYou(mine), forYou(quiet)]).toEqual([4, 3]);
  expect([nextUnread(mine, "1", 1)?.id, nextUnread(quiet, "3", 1)?.id]).toEqual([3, undefined]);
});
