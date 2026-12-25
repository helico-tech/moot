import { type QueryClient, useQuery } from "@tanstack/react-query";
import { call, type Schema, words } from "@/api/client";
import { type Boot, CHANNELS, putChannel } from "@/api/events";
import { useBoot } from "@/app/boot";
import { toast } from "@/components/ui/toast";
import { keep, kept } from "@/lib/kept";

export type Channel = Schema<"Channel">;

export const channelIcon = ({ kind }: Channel) => (kind === "private" ? "lock" : "hash");

/** "1 person", "12 people" */
export const people = ({ member_count: count }: Channel) => `${count} ${count === 1 ? "person" : "people"}`;

export const byName = (a: Channel, b: Channel) => (a.name ?? "").localeCompare(b.name ?? "");

/** The ones of the sidebar, by name: those you are in. An archived one is found in the list of all channels. */
export const listed = ({ channels }: Boot) => channels.filter(({ kind, archived_at, me }) => kind !== "dm" && archived_at === null && me).sort(byName);

/** The one of an address: `/c/<id>`, or `/c/<name>`. */
export const channelAt = (channels: Channel[], at = "") => channels.find(({ id }) => String(id) === at) ?? channels.find(({ name }) => name === at.toLowerCase());

/** Every channel that you can read, the archived ones too. The events keep yours up to date; the others are read when somebody looks for them. */
export function useChannels(enabled = true) {
  const { channels: known } = useBoot();
  const { data, isFetching, error, refetch } = useQuery({
    queryKey: CHANNELS,
    // shortcut: the first 1000 channels, get the next page when a workspace has more than that
    queryFn: async ({ signal }) => (await call("channel.list", { archived: true, limit: 1000 }, signal)).items.filter(({ kind }) => kind === "public"),
    enabled,
  });
  // Of yours the events know more. Of the others they do not say who comes and goes: there the list does.
  const mine = data ? known.filter(({ me }) => me) : known;
  const others = data?.filter(({ id }) => !mine.some((channel) => channel.id === id)).map((channel) => ({ ...channel, me: null })) ?? [];
  return { channels: [...mine, ...others], loaded: data !== undefined, loading: isFetching, failed: error !== null, again: () => void refetch() };
}

/** The channel of an address: yours, or a public one that you look at. */
export function useChannel(at: string | undefined) {
  const { channels: mine } = useBoot(), known = channelAt(mine, at), rest = useChannels(!known);
  return { ...rest, channel: known ?? channelAt(rest.channels, at) };
}

/** Puts you in a public channel: here at once, and out of it again when the server says no. */
export async function join(qc: QueryClient, channel: Channel) {
  const read = channel.last_message_id ?? 0;
  const me = { channel_id: channel.id, last_read_id: read, notify: null, unread_count: 0, mention_count: 0, unread_thread_ids: [], counted_to: read };
  putChannel(qc, { ...channel, member_count: channel.member_count + 1, me });
  try {
    putChannel(qc, await call("channel.join", { channel: channel.id }));
  } catch (error) {
    putChannel(qc, channel);
    toast(words(error), { kind: "error" });
  }
}

export const setLast = (id: number) => keep("last", String(id));

/** Where `/` leads: the conversation that was open last in this browser, or else `#general`, or else the first one. */
export function lastConversation(boot: Boot) {
  const last = kept("last"), mine = boot.channels.filter(({ me }) => me);
  return (mine.find(({ id }) => String(id) === last) ?? mine.find(({ id }) => id === boot.workspace.general_id) ?? listed(boot)[0])?.id;
}
