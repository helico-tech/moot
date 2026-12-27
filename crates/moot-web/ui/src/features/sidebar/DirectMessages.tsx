import { type MouseEvent, useRef, useState } from "react";
import { flushSync } from "react-dom";
import type { Boot } from "@/api/events";
import { useNotSent } from "@/api/unsent";
import { IconButton } from "@/components/ui/icon-button";
import { NavItem } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { directs, stateOf } from "@/features/conversation/channels";
import { TalkItem } from "./TalkItem";

const FIRST = 15;

type Props = { boot: Boot; /** The conversation of the address. */ open: string | undefined; onNew: (event: MouseEvent) => void; /** That is on its way. */ waits: boolean };

/** The newest direct messages, and every one with something new or not sent. The others come with a press. */
export function DirectMessages({ boot, open, onNew, waits }: Props) {
  const [all, setAll] = useState(false), list = useRef<HTMLUListElement>(null), rows = directs(boot, open), unsent = useNotSent(boot.me.user.id);
  const shown = rows.filter((row, i) => all || i < FIRST || stateOf(row, boot) === "unread" || unsent.some(({ channel_id }) => channel_id === row.id) || String(row.id) === open), more = rows.length - shown.length;
  const showAll = () => {
    const at = rows.findIndex((row) => !shown.includes(row));
    flushSync(() => setAll(true));
    list.current?.children[at]?.querySelector<HTMLElement>("a")?.focus(); // the button is gone
  };
  return (
    // A group, as the channels are: its rows can have the names of authors on the page.
    <div role="group" aria-label="Direct messages" className="px-2">
      <SectionLabel action={<IconButton icon="plus" label="New message" keys="Mod+Shift+K" size="sm" loading={waits} onClick={onNew} />}>Direct messages</SectionLabel>
      <ul ref={list}>
        {shown.map((channel) => <li key={channel.id}><TalkItem channel={channel} boot={boot} open={open} /></li>)}
        {more > 0 && <li><NavItem icon="chevron-down" name={`Show ${more} more`} onClick={showAll} /></li>}
      </ul>
    </div>
  );
}
