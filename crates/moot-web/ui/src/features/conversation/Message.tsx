import { memo, type ReactNode } from "react";
import type { Message as Of } from "@/api/messages";
import { Avatar, type Face } from "@/components/ui/avatar";
import { Tag } from "@/components/ui/tag";
import { moment, sameDay, shortTime, time } from "@/lib/format";
import { cn } from "@/lib/utils";

const JOINS = 5 * 60_000;

/** Whether it belongs to the one before it: the same author, soon after it, on the same day (ui.md, section 6). */
export const joins = (message: Of, before: Of | undefined) =>
  before !== undefined && before.user_id === message.user_id && message.created_at - before.created_at < JOINS && sameDay(message.created_at, before.created_at);

type Props = {
  message: Of;
  author: Face;
  joined: boolean;
  /** Tab stops here. */
  stop: boolean;
  /** Somebody was sent to it. */
  lit: boolean;
  /** It is on its way to the server. That shows only when it takes a while. */
  sending?: boolean;
  /** Below the text. */
  children?: ReactNode;
};

export const Message = memo(function Message({ message: { text, created_at }, author, joined, stop, lit, sending = false, children }: Props) {
  const at = time(created_at), clock = { dateTime: new Date(created_at).toISOString(), title: moment(created_at) };
  return (
    <article
      data-slot="message"
      aria-label={`${author.name}, ${at}`}
      tabIndex={stop ? 0 : -1}
      className={cn("group/message flex gap-3 px-(--gutter) transition-colors -outline-offset-2 hover:bg-row-hover", joined ? "py-0.5" : "pt-2 pb-0.5", lit && "bg-selected hover:bg-selected")}
    >
      {joined ? (
        // The name of the message says it, so this is for the eye alone.
        <span aria-hidden="true" className="flex h-[22px] w-9 shrink-0 items-center justify-end max-sm:h-6">
          <time {...clock} className="text-xs text-faint tabular-nums opacity-0 group-hover/message:opacity-100 group-focus-visible/message:opacity-100">{shortTime(created_at)}</time>
        </span>
      ) : <Avatar user={author} className="mt-0.5" />}
      <div className="min-w-0 max-w-170 flex-1">
        {!joined && (
          <div className="flex h-5 items-baseline gap-2 max-sm:h-[22px]">
            <span data-slot="message-author" title={author.name} className="truncate text-base font-semibold">{author.name}</span>
            {author.kind === "bot" && <Tag className="self-center">Bot</Tag>}
            <time {...clock} className="shrink-0 text-xs text-faint tabular-nums">{at}</time>
          </div>
        )}
        <p data-slot="message-text" dir="auto" className={cn("text-base wrap-anywhere whitespace-pre-wrap", sending && "animate-sending text-muted-foreground")}>{text}</p>
        {children}
      </div>
    </article>
  );
});
