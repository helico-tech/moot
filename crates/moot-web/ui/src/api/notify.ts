import type { QueryClient } from "@tanstack/react-query";
import { toast } from "@/components/ui/toast";
import { call, type Input, type Schema, words } from "./client";
import { BOOT, type Boot, patchBoot, putLevel } from "./events";

export type Level = Schema<"Notify">;
/** What somebody can choose for one channel: a level, or that it is as in their settings. */
export type Choice = Input<"channel.set_notify">["notify"];

/** The level that somebody wants last, of each channel where one is on its way, and of all the others. */
const wanted = new Map<number | "mine", Choice>();

/** Shows a level at once with `put`, and what the server had again when it refuses. */
async function change<L extends Choice>(of: number | "mine", level: L, there: string, put: (level: string) => void, tell: (level: L) => Promise<unknown>) {
  const waits = wanted.has(of);
  let known = there;
  wanted.set(of, level);
  put(level);
  if (waits) return;
  // One at a time: two quick choices could arrive the other way round.
  try {
    for (let want; (want = wanted.get(of) as L) !== known; known = want) await tell(want);
  } catch (error) {
    toast(words(error), { kind: "error" });
  }
  wanted.delete(of);
  put(known);
}

/** Says what I hear of a channel. */
export const setNotify = (qc: QueryClient, channel: number, level: Choice) =>
  change(channel, level, qc.getQueryData<Boot>(BOOT)?.channels.find(({ id }) => id === channel)?.me?.notify ?? "default", (level) => putLevel(qc, channel, level), (notify) => call("channel.set_notify", { channel, notify }));

/** Says what I hear of every channel that has no level of its own. */
export const setMyNotify = (qc: QueryClient, level: Level) =>
  change("mine", level, qc.getQueryData<Boot>(BOOT)?.me.notify ?? level, (notify) => qc.setQueryData<Boot>(BOOT, (boot) => boot && patchBoot(boot, { type: "notify.updated", at: 0, data: { notify, membership: null } })), (notify) => call("user.update", { notify }));
