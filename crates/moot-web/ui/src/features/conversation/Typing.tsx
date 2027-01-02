import type { Boot } from "@/api/events";
import { useTyping } from "@/api/typing";
import { cn } from "@/lib/utils";

/** The names of who is writing in a channel. */
export function useTypists(channel: number, { users }: Pick<Boot, "users">) {
  return useTyping(channel).map((id) => users.find((user) => user.id === id)?.name ?? "Somebody");
}

/** "Priya Nair and Daan Visser are typing…". A long name gives way, each by itself: the short one beside it stays whole, and so does the rest. */
export const Typing = ({ who }: { who: string[] }) => {
  const [one, two] = who.length > 2 ? ["Several people"] : who;
  return (
    <p className={cn("mr-auto grid min-w-0 whitespace-pre", two ? "grid-cols-[minmax(0,max-content)_auto_minmax(0,max-content)_auto]" : "grid-cols-[minmax(0,max-content)_auto]")}>
      <span title={one} className="truncate">{one}</span>
      {two && <><span> and </span><span title={two} className="truncate">{two}</span></>}
      <span>{who.length > 1 ? " are typing…" : " is typing…"}</span>
    </p>
  );
};
