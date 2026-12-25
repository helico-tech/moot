import { type MouseEvent, useRef, useState } from "react";
import { flushSync } from "react-dom";
import type { Boot } from "@/api/events";
import { IconButton } from "@/components/ui/icon-button";
import { NavItem } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { directs, nameOf, others } from "@/features/conversation/channels";

const FIRST = 15;

type Props = { boot: Boot; /** The conversation of the address. */ open: string | undefined; onNew: (event: MouseEvent) => void };

/** The newest direct messages, and every one with something new. The others come with a press. */
export function DirectMessages({ boot, open, onNew }: Props) {
  const [all, setAll] = useState(false), list = useRef<HTMLUListElement>(null), rows = directs(boot, open);
  const shown = rows.filter(({ id, me }, i) => all || i < FIRST || me!.unread_count > 0 || String(id) === open), more = rows.length - shown.length;
  const showAll = () => {
    const at = rows.findIndex((row) => !shown.includes(row));
    flushSync(() => setAll(true));
    list.current?.children[at]?.querySelector<HTMLElement>("a")?.focus(); // the button is gone
  };
  return (
    // A group, as the channels are: its rows can have the names of authors on the page.
    <div role="group" aria-label="Direct messages" className="px-2">
      <SectionLabel action={<IconButton icon="plus" label="New message" keys="Mod+Shift+K" size="sm" onClick={onNew} />}>Direct messages</SectionLabel>
      <ul ref={list}>
        {shown.map((channel) => (
          <li key={channel.id}>
            <NavItem name={nameOf(channel, boot)} user={others(channel, boot)[0]} to={`/c/${channel.id}`} state={channel.me!.unread_count > 0 ? "unread" : "read"} count={channel.me!.mention_count} selected={open === String(channel.id)} />
          </li>
        ))}
        {more > 0 && <li><NavItem icon="chevron-down" name={`Show ${more} more`} onClick={showAll} /></li>}
      </ul>
    </div>
  );
}
