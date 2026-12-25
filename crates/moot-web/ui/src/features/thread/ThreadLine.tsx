import type { Message } from "@/api/messages";
import { AvatarGroup, type Face } from "@/components/ui/avatar";
import { sameDay, shortMoment, time } from "@/lib/format";
import { cn } from "@/lib/utils";

/** "1 reply", "4 replies" */
export const replies = (count: number) => `${count} ${count === 1 ? "reply" : "replies"}`;

type Props = {
  root: Message;
  /** Who replied last, latest first. */
  users: Face[];
  /** Now, to know what is of another day. */
  today: number;
  /** There are replies for you that you have not seen. */
  news: boolean;
  /** Tab goes to it from its message, and not from all the others: the list is one stop. */
  stop: boolean;
  onOpen: () => void;
};

/** Below a message: the way to its thread. */
export function ThreadLine({ root: { reply_count, last_reply_at }, users, today, news, stop, onOpen }: Props) {
  const isToday = last_reply_at !== null && sameDay(last_reply_at, today);
  return (
    // Its ground goes further out to the left than what is in it, which stands on the column of the texts. With a mouse it ends there, or a pill over the list would lie on it.
    <button type="button" tabIndex={stop ? 0 : -1} onClick={onOpen} className="group/thread mt-1 -ml-1.5 flex h-7 max-w-[calc(100%+6px)] items-center rounded-md px-1.5 text-left text-sm transition-colors hover:bg-accent active:bg-pressed max-sm:h-11 max-sm:w-[calc(100%+6px)]">
      <span data-slot="message-thread" className="flex min-w-0 items-center gap-2">
        <AvatarGroup users={users} className="shrink-0" />
        <span className={cn("shrink-0 text-link tabular-nums group-hover/thread:underline", news ? "font-semibold" : "font-medium")}>{replies(reply_count)}</span>
        {news && <span className="size-2 shrink-0 rounded-full border-4 border-brand"><span className="sr-only">, new</span></span>}
        {last_reply_at !== null && (
          // Where both do not fit, the words wrap to a second line, which does not show: the time stays whole.
          <span className="flex h-lh min-w-0 flex-row-reverse flex-wrap justify-end overflow-hidden text-xs whitespace-pre text-muted-foreground tabular-nums">
            <span>{isToday ? "Last reply at " : "Last reply "}</span>
            <span className="-order-1">{isToday ? time(last_reply_at) : shortMoment(last_reply_at, today)}</span>
          </span>
        )}
      </span>
    </button>
  );
}
