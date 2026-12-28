import { useEffect, useEffectEvent, useRef } from "react";
import { matchPath, useNavigate } from "react-router";
import type { Boot } from "@/api/events";
import { ApiError } from "@/api/client";
import { sorry } from "@/api/failed";
import { type Unsent, useNotSent } from "@/api/unsent";
import { type Fallen, onFallen } from "@/api/uploads";
import { toast } from "@/components/ui/toast";
import { within } from "@/lib/address";
import { useNarrow } from "@/lib/phone";
import { say } from "@/lib/say";
import { nameOf } from "./channels";

/** The address of the page, without that of the workspace. */
const here = () => within(location.pathname) ?? "/";

/** Says that a message was not sent. Beside it stands "Not sent.", for who sees it; who has gone somewhere else gets a toast, one for each conversation. */
export function Failures({ boot }: { boot: Boot }) {
  const all = useNotSent(boot.me.user.id), navigate = useNavigate(), narrow = useNarrow();
  const known = useRef(new Set(all.map(({ nonce }) => nonce))); // those from before a reload are no news

  /** Whether the page shows it, or is about to: the browser's address is ahead of what is drawn. In a narrow window a pane lies over the conversation. */
  const shows = ({ channel_id, thread_id }: Pick<Unsent, "channel_id" | "thread_id">) => {
    const pathname = here();
    const at = matchPath("/c/:channel/*", pathname)?.params, root = matchPath("/c/:channel/t/:root", pathname)?.params.root;
    return at?.channel === String(channel_id) && (thread_id === null ? !(narrow && at["*"]) : root === String(thread_id));
  };
  const lead = (to: string, id: number, count: number, number?: string) => {
    const channel = boot.channels.find((one) => one.id === id), what = count > 1 ? `${count} messages` : "Message";
    toast(`${what} not sent${channel ? ` ${channel.kind === "dm" ? "to" : "in"} ${nameOf(channel, boot)}` : ""}.`, { kind: "error", about: to, number, action: { label: "Open", run: () => navigate(to, { state: { from: here() } }) } });
  };
  const at = (id: number, root: number | null) => `/c/${id}${root === null ? "" : `/t/${root}`}`;
  const tell = useEffectEvent(() => {
    const failed = all.filter(({ nonce }) => !known.current.has(nonce)), away = Map.groupBy(failed.filter((one) => !shows(one)), ({ channel_id, thread_id }) => at(channel_id, thread_id));
    known.current = new Set(all.map(({ nonce }) => nonce));
    if (failed.some(shows)) say("Message not sent", { now: true });
    for (const [to, some] of away) lead(to, some[0]!.channel_id, some.length, some.at(-1)!.request);
  });
  // The tile of a file says that it failed. Why, it does not, and who is somewhere else hears that the message has not gone.
  const tellFile = useEffectEvent(({ channel, thread, why, held }: Fallen) => {
    if (why instanceof ApiError && why.code !== "network") sorry(why);
    if (shows({ channel_id: channel, thread_id: thread })) say("Upload failed", { now: true });
    else if (held) lead(at(channel, thread), channel, 1);
  });
  useEffect(() => onFallen((one) => tellFile(one)), []);
  useEffect(() => tell(), [all]);
  return null;
}
