import { type QueryClient, useQuery } from "@tanstack/react-query";
import { call, type Schema, words } from "@/api/client";
import { BOOT, type Boot, CHANNELS, putChannel } from "@/api/events";
import type { Choice, Level } from "@/api/notify";
import { useBoot } from "@/app/boot";
import { toast } from "@/components/ui/toast";
import { keep, kept } from "@/lib/kept";

export type Channel = Schema<"Channel">;
export type Person = Schema<"User">;

/** Whether not everybody can look into it. So is one of a kind that this version does not know. */
export const isPrivate = ({ kind }: Pick<Channel, "kind">) => kind !== "public" && kind !== "dm";
export const channelIcon = (channel: Channel) => (isPrivate(channel) ? "lock" : "hash");

/** "1 person", "12 people" */
export const people = ({ member_count: count }: { member_count: number }) => `${count} ${count === 1 ? "person" : "people"}`;

/** Whether there is a bot that is not in #general, where all people are. */
export const lacksBot = ({ member_count }: Channel, { users }: Boot) => member_count < users.filter(({ deactivated_at }) => deactivated_at === null).length;

export const byName = (a: Channel, b: Channel) => (a.name ?? "").localeCompare(b.name ?? "");

/** The ones of the sidebar, by name: those you are in. An archived one is found in the list of all channels. */
export const listed = ({ channels }: Boot) => channels.filter(({ kind, archived_at, me }) => kind !== "dm" && archived_at === null && me).sort(byName);

/** Who you talk to in a direct message. In your notes to yourself that is you. */
export function others({ member_ids }: Channel, { me, users }: Pick<Boot, "me" | "users">) {
  const ids = member_ids?.filter((id, _, all) => id !== me.user.id || all.length === 1) ?? [];
  return ids.flatMap((id) => users.find((user) => user.id === id) ?? []);
}

/** Whether somebody is there. Bots and the deactivated have no presence. */
export const presenceOf = ({ id, kind, deactivated_at }: Person, { active_user_ids }: Pick<Boot, "active_user_ids">) =>
  kind === "bot" || deactivated_at !== null ? undefined : active_user_ids.includes(id) ? "active" : "away";

/** What a conversation is called: "#general", "Tom Becker", "Priya Nair, Jonas Weber". Your notes to yourself: "Mia Larsen (you)". */
export const nameOf = (channel: Channel, boot: Boot) => (channel.name === null ? others(channel, boot).map(({ id, name }) => (id === boot.me.user.id ? `${name} (you)` : name)).join(", ") : `#${channel.name}`);

/** Whether you can write there. Not in an archived channel, and not in a direct message where whoever else was in it is deactivated. */
export const takesText = (channel: Channel, boot: Pick<Boot, "me" | "users">) =>
  !!channel.me && channel.archived_at === null && !(channel.kind === "dm" && others(channel, boot).every(({ deactivated_at }) => deactivated_at !== null));

const at = ({ last_message_at, created_at }: Channel) => last_message_at ?? created_at;

/** Your direct messages, the newest message first. One that somebody else has only opened is not among them, unless it is this one that you look at. */
export const directs = ({ channels, me }: Boot, open?: string) => channels
  .filter((channel) => channel.kind === "dm" && channel.me && (channel.last_message_id !== null || channel.created_by === me.user.id || String(channel.id) === open))
  .sort((a, b) => at(b) - at(a) || b.id - a.id);

/** All of the sidebar, from top to bottom. */
export const conversations = (boot: Boot, open?: string) => [...listed(boot), ...directs(boot, open)];

const LEVELS: Record<Level, true> = { all: true, mentions: true, none: true }, isLevel = (one: string): one is Level => Object.hasOwn(LEVELS, one);
/** What you hear of everything without a level of its own. */
export const myLevel = ({ notify }: Boot["me"]) => (isLevel(notify) ? notify : "mentions");
/** What you hear of it: its own level, or else yours. One that this version does not know counts as none of its own. */
export const levelOf = ({ me }: Channel, boot: Boot) => (me && isLevel(me.notify) ? me.notify : myLevel(boot.me));

/** What you chose for it. */
export const choiceOf = ({ me }: Channel): Choice => (me && isLevel(me.notify) ? me.notify : "default");

/** How its row in the sidebar stands. One of which you hear nothing never says that something is new, though the server counts it. */
export const stateOf = (channel: Channel, boot: Boot) => (levelOf(channel, boot) === "none" ? "quiet" : channel.me!.unread_count > 0 ? "unread" : "read");

/** How many messages are for you, over all conversations, or all but one: the sum of what the sidebar shows in its pills. */
export const forYou = (boot: Boot, but?: number) =>
  boot.channels.reduce((sum, channel) => sum + (channel.me && channel.archived_at === null && channel.id !== but && levelOf(channel, boot) !== "none" ? channel.me.mention_count : 0), 0);

/** The next one with something new after this one in the sidebar, or before it. After the last one comes the first. */
export function nextUnread(boot: Boot, open: string | undefined, step: 1 | -1) {
  const all = conversations(boot, open), at = all.findIndex(({ id }) => String(id) === open), start = at < 0 && step < 0 ? all.length : at;
  for (let n = 1; n <= all.length; n++) {
    const one = all[(start + n * step + 2 * all.length) % all.length]!;
    if (String(one.id) !== open && stateOf(one, boot) === "unread") return one;
  }
}

/** The one of an address: `/c/<id>`, or `/c/<name>`. */
export const channelAt = (channels: Channel[], at = "") => channels.find(({ id }) => String(id) === at) ?? channels.find(({ name }) => name === at.toLowerCase());

/** Every channel that you can read, the archived ones too. The events keep yours up to date; the others are read when somebody looks for them. */
export const useChannels = (enabled = true) => useChannelsWith(useBoot().channels, enabled);

/** The same for what stands beside the pages. */
export function useChannelsWith(known: Channel[], enabled: boolean) {
  const { data, isFetching, error, refetch } = useQuery({
    queryKey: CHANNELS,
    // shortcut: the first 1000 channels, get the next page when a workspace has more than that
    queryFn: async ({ signal }) => (await call("channel.list", { include_archived: true, limit: 1000 }, signal)).items.filter(({ kind }) => kind === "public"),
    enabled,
  });
  // Of yours the events know more. Of the others they do not say who comes and goes: there the list does.
  const mine = data ? known.filter(({ me }) => me) : known;
  const others = data?.filter(({ id }) => !mine.some((channel) => channel.id === id)).map((channel) => ({ ...channel, me: null })) ?? [];
  return { channels: [...mine, ...others], loaded: data !== undefined, loading: isFetching, failed: error !== null, again: () => void refetch() };
}

/** The channel of an address: yours, or a public one that you look at. */
export function useChannel(at: string | undefined) {
  const { channels: known } = useBoot(), yours = channelAt(known.filter(({ me }) => me), at), rest = useChannels(!yours);
  // One that you have left is known too, but nobody tells you who came and went since. It is here until the list has it.
  return { ...rest, channel: yours ?? channelAt(rest.channels, at) ?? channelAt(known, at) };
}

/** Puts you in a public channel: here at once, and out of it again when the server says no. */
export async function join(qc: QueryClient, channel: Channel) {
  const read = channel.last_message_id ?? 0;
  // Only your place in it is new: `channel` can be old by now, as after an "Undo", and the events have said more since.
  const place = (member_count: number, me: Channel["me"]) => {
    const now = qc.getQueryData<Boot>(BOOT)?.channels.find(({ id }) => id === channel.id);
    putChannel(qc, { ...channel, ...now, member_count, me });
  };
  place(channel.member_count + 1, { channel_id: channel.id, last_read_id: read, notify: "default", unread_count: 0, mention_count: 0, unread_thread_ids: [], counted_to: read });
  try {
    putChannel(qc, await call("channel.join", { channel: channel.id }));
  } catch (error) {
    place(channel.member_count, null);
    void qc.invalidateQueries({ queryKey: CHANNELS });
    toast(words(error), { kind: "error" });
  }
}

/** Opens an archived channel again. */
export async function bringBack(qc: QueryClient, channel: number) {
  try { putChannel(qc, await call("channel.unarchive", { channel })); } catch (error) { toast(words(error), { kind: "error" }); }
}

export const setLast = (id: number) => keep("last", String(id));

/** Where `/` leads: the conversation that was open last in this browser, or else `#general`, or else the first one. */
export function lastConversation(boot: Boot) {
  const last = kept("last"), mine = boot.channels.filter(({ me }) => me);
  return (mine.find(({ id }) => String(id) === last) ?? mine.find(({ id }) => id === boot.workspace.general_channel_id) ?? listed(boot)[0])?.id;
}
