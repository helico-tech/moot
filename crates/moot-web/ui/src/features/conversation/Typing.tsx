import type { Boot } from "@/api/events";
import { useTyping } from "@/api/typing";
import { names } from "@/lib/format";

/** The names of who is writing in a channel. */
export function useTypists(channel: number, { users }: Pick<Boot, "users">) {
  return useTyping(channel).map((id) => users.find((user) => user.id === id)?.name ?? "Somebody");
}

/** "Priya Nair is typing…". A long name gives way, and what they do stays. */
export const Typing = ({ who }: { who: string[] }) => (
  <p className="mr-auto flex min-w-0 whitespace-pre">
    <span className="truncate">{who.length > 2 ? "Several people" : names(who)}</span>
    <span className="shrink-0">{who.length > 1 ? " are typing…" : " is typing…"}</span>
  </p>
);
