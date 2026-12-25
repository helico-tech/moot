import type { QueryClient } from "@tanstack/react-query";
import { toast } from "@/components/ui/toast";
import { call, words } from "./client";
import { type Message, patchReaction, reacting, reactionKey } from "./messages";

/** What somebody wants last, of each that is on its way. */
const wanted = new Map<string, boolean>();

/** Puts my reaction on a message, or takes it off. It shows at once, and is undone when the server refuses. */
export async function react(qc: QueryClient, { id: message_id, channel_id, reactions }: Message, emoji: string, user_id: number, on: boolean) {
  const data = { channel_id, message_id, emoji, user_id }, key = reactionKey(data);
  const show = (on: boolean) => patchReaction(qc, { type: on ? "reaction.added" : "reaction.removed", at: 0, data });
  if (!reacting.has(key) && reactions.some((one) => one.emoji === emoji && one.user_ids.includes(user_id)) === on) return;
  show(on);
  wanted.set(key, on);
  if (reacting.has(key)) return;
  // One at a time: two quick presses could arrive the other way round.
  reacting.set(key, undefined);
  let there = !on;
  try {
    for (let want; (want = wanted.get(key)!) !== there; there = want) await call(want ? "message.react" : "message.unreact", { message_id, emoji });
  } catch (error) {
    // An answer can get lost after the server did it. Its event has said so then.
    there = reacting.get(key) ?? there;
    if (there !== wanted.get(key)) toast(words(error), { kind: "error" });
  }
  reacting.delete(key);
  wanted.delete(key);
  show(there); // also when a list has been read meanwhile
}
