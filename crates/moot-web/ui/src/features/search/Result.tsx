import { memo } from "react";
import { Link } from "react-router";
import type { Schema } from "@/api/client";
import type { Boot } from "@/api/events";
import { Avatar } from "@/components/ui/avatar";
import { Icon } from "@/components/ui/icon";
import { Tag } from "@/components/ui/tag";
import { type Channel, channelIcon, nameOf, others } from "@/features/conversation/channels";
import { moment, sameDay, shortMoment, time } from "@/lib/format";
import { excerpt } from "@/lib/marks";
import { plain } from "@/lib/markdown";
import { SEARCH } from "./pages";

type Message = Schema<"Message">;

/** Where it stands: in its conversation, or in its thread. */
const placeOf = ({ id, channel_id, thread_id }: Message) => (thread_id === null ? `/c/${channel_id}?m=${id}` : `/c/${channel_id}/t/${thread_id}?m=${id}`);

/** The words of a message with what was found marked. A word that one does not read, as in the address of a link, shows with the marks of the text around it. */
function Text({ text, typed }: { text: string; typed: string }) {
  const read = excerpt(plain(text), typed), pieces = read.some(({ found }) => found) ? read : excerpt(text, typed);
  return (
    <span dir="auto" className="line-clamp-3 text-base wrap-anywhere">
      {pieces.map(({ text, found }, i) => (found ? <mark key={i} className="rounded-sm bg-mark text-foreground">{text}</mark> : text))}
    </span>
  );
}

type Props = {
  message: Message;
  /** Undefined until the list of all channels is there. */
  channel: Channel | undefined;
  boot: Boot;
  typed: string;
  today: number;
};

/** One message that was found. All of it leads to its place. */
export const Result = memo(function Result({ message, channel, boot, typed, today }: Props) {
  const { id, user_id, created_at, thread_id, text } = message, author = boot.users.find((user) => user.id === user_id), other = channel?.kind === "dm" ? others(channel, boot)[0] : undefined;
  return (
    <li className="relative before:absolute before:inset-x-2 before:top-0 before:border-t before:border-border first:before:hidden">
      <Link data-id={id} to={placeOf(message)} state={{ from: SEARCH }} className="block scroll-my-3 rounded-md px-2 py-3 transition-colors outline-none hover:bg-accent focus-visible:focus-ring focus-visible:outline-offset-0 active:bg-pressed">
        <span className="flex h-5 items-center gap-1 text-xs text-muted-foreground">
          <span className="grid w-5 shrink-0 place-items-center">{other ? <Avatar user={other} size={20} /> : channel && <Icon name={channelIcon(channel)} />}</span>
          <span className="truncate">{channel && (channel.kind === "dm" ? nameOf(channel, boot) : channel.name)}</span>
          {channel && channel.archived_at !== null && <Tag>Archived</Tag>}
        </span>
        <span className="mt-1 flex gap-3">
          {author && <span className="mt-0.5 shrink-0"><Avatar user={author} /></span>}
          <span className="min-w-0 flex-1">
            <span className="flex items-baseline gap-2">
              <span title={author?.name} className="truncate text-base font-semibold">{author?.name}</span>
              {author?.kind === "bot" && <Tag>Bot</Tag>}
              <span title={moment(created_at)} className="shrink-0 text-xs text-muted-foreground">
                {sameDay(created_at, today) ? time(created_at) : shortMoment(created_at, today)}{thread_id !== null && " · in a thread"}
              </span>
            </span>
            <Text text={text} typed={typed} />
          </span>
        </span>
      </Link>
    </li>
  );
});
