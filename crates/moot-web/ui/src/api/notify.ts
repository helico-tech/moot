import type { QueryClient } from "@tanstack/react-query";
import { toast } from "@/components/ui/toast";
import { call, type Schema, words } from "./client";
import { BOOT, type Boot, putLevel } from "./events";

export type Level = Schema<"Notify">;

/** The level that somebody wants last, of each channel where one is on its way. */
const wanted = new Map<number, Level>();

/** Says what I hear of a channel. It shows at once, and is undone when the server refuses. */
export async function setNotify(qc: QueryClient, channel: number, level: Level) {
  const waits = wanted.has(channel);
  wanted.set(channel, level);
  let there = qc.getQueryData<Boot>(BOOT)?.channels.find(({ id }) => id === channel)?.me?.notify ?? null;
  putLevel(qc, channel, level);
  if (waits) return;
  // One at a time: two quick choices could arrive the other way round.
  try {
    for (let want; (want = wanted.get(channel)!) !== there; there = want) await call("channel.set_notify", { channel, notify: want });
  } catch (error) {
    toast(words(error), { kind: "error" });
  }
  wanted.delete(channel);
  putLevel(qc, channel, there);
}
