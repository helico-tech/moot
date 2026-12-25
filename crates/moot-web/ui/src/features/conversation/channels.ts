import type { Boot } from "@/api/events";
import type { Schema } from "@/api/client";

type Channel = Schema<"Channel">;

export const channelIcon = ({ kind }: Channel) => (kind === "private" ? "lock" : "hash");

/** The ones of the sidebar, by name. An archived one is found in the list of all channels. */
export const listed = ({ channels }: Boot) =>
  channels.filter(({ kind, archived_at }) => kind !== "dm" && archived_at === null).sort((a, b) => (a.name ?? "").localeCompare(b.name ?? ""));

const LAST = "moot.last";
export function setLast(id: number) {
  try { localStorage.setItem(LAST, String(id)); } catch { /* storage blocked: `/` leads to #general */ }
}

/** Where `/` leads: the conversation that was open last in this browser, or else `#general`, or else the first one. */
export function lastConversation(boot: Boot) {
  let last: string | null = null;
  try { last = localStorage.getItem(LAST); } catch { /* the same */ }
  const { channels, workspace } = boot;
  return (channels.find(({ id }) => String(id) === last) ?? channels.find(({ id }) => id === workspace.general_id) ?? listed(boot)[0])?.id;
}
