import type { Boot } from "@/api/events";
import type { Schema } from "@/api/client";
import { keep, kept } from "@/lib/kept";

type Channel = Schema<"Channel">;

export const channelIcon = ({ kind }: Channel) => (kind === "private" ? "lock" : "hash");

/** The ones of the sidebar, by name. An archived one is found in the list of all channels. */
export const listed = ({ channels }: Boot) =>
  channels.filter(({ kind, archived_at }) => kind !== "dm" && archived_at === null).sort((a, b) => (a.name ?? "").localeCompare(b.name ?? ""));

/** The one of an address: `/c/<id>`, or `/c/<name>`. */
export const channelAt = ({ channels }: Boot, at: string | undefined) => channels.find(({ id }) => String(id) === at) ?? channels.find(({ name }) => name === at);

export const setLast = (id: number) => keep("last", String(id));

/** Where `/` leads: the conversation that was open last in this browser, or else `#general`, or else the first one. */
export function lastConversation(boot: Boot) {
  const { channels, workspace } = boot, last = kept("last");
  return (channels.find(({ id }) => String(id) === last) ?? channels.find(({ id }) => id === workspace.general_id) ?? listed(boot)[0])?.id;
}
