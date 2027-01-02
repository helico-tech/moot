import { type KeyboardEvent, type MouseEvent, type ReactNode, useLayoutEffect, useRef } from "react";
import { Link, useLocation } from "react-router";
import { pressed } from "@/lib/keys";
import { cn } from "@/lib/utils";
import { Avatar, type Face } from "./avatar";
import { CountPill } from "./count-pill";
import { Icon, type IconName } from "./icon";
import { Spinner } from "./spinner";
import { Tooltip } from "./tooltip";

const LOOK = {
  read: "text-muted-foreground",
  unread: "font-semibold text-foreground",
  quiet: "text-faint active:text-muted-foreground",
};

type Props = {
  name: string;
  icon?: IconName;
  /** A face in place of the icon. */
  user?: Face;
  presence?: "active" | "away";
  /** `unread`: something is new. `quiet`: this channel never says so. */
  state?: keyof typeof LOOK;
  /** Messages for you. A quiet row shows none. */
  count?: number;
  /** How many of your own messages there did not get through. */
  unsent?: number;
  warning?: string;
  /** This is what the main area shows. */
  selected?: boolean;
  /** Where it goes. A row without it is a button, for `onClick`. */
  to?: string;
  onClick?: (event: MouseEvent) => void;
  /** What it opens is on its way: a spinner in place of the icon. */
  loading?: boolean;
  className?: string;
};

/** A row of the sidebar: a channel, a person or an action. */
export function NavItem({ name, icon, user, presence, state = "read", count = 0, unsent = 0, warning, selected = false, to, onClick, loading = false, className }: Props) {
  const news = state === "quiet" ? 0 : count, unread = state === "unread" || news > 0;
  const from = useLocation().pathname; // so that the arrow on a phone goes back, and not on
  // "website, 1 new for you" · "deploys, unread" · "general, 1 message not sent" · "Daan Visser, active". What one sees is hidden, or its count would run into the name.
  const said = [name, news > 0 ? `${news} new for you` : unread ? "unread" : state === "quiet" && "quiet", unsent > 0 && `${unsent} ${unsent === 1 ? "message" : "messages"} not sent`, presence].filter(Boolean).join(", ");
  const row = {
    "data-slot": "nav-item",
    "aria-description": warning,
    onClick,
    "aria-busy": loading || undefined,
    className: cn(
      "relative block w-full rounded-md text-left text-sm transition-colors select-none hover:bg-accent focus-visible:outline-offset-0 active:bg-pressed",
      unread ? LOOK.unread : LOOK[state],
      selected && "bg-selected text-foreground hover:bg-selected active:bg-selected active:text-foreground forced-colors:border",
      className,
    ),
    children: (
      <>
        <span className="sr-only">{said}</span>
        <span aria-hidden="true" className="flex h-7 items-center gap-2 px-2 max-sm:h-11">
          <span className="grid w-5 shrink-0 place-items-center">
            {loading ? <Spinner /> : user ? <Avatar user={user} size={20} presence={presence} /> : icon && <Icon name={icon} className="max-sm:size-5" />}
          </span>
          <span className="flex-1 truncate">{name}</span>
          {(unsent > 0 || warning) && <Icon name="warning" className="text-destructive" />}
          {state === "quiet" ? <Icon name="bell-off" className={cn(selected && "text-muted-foreground")} /> : <CountPill count={news} />}
        </span>
      </>
    ),
  };
  return (
    <Tooltip text={name} side="right" whenCut>
      {to === undefined ? <button type="button" {...row} /> : <Link to={to} state={{ from }} aria-current={selected ? "page" : undefined} {...row} />}
    </Tooltip>
  );
}

const STEPS = { Up: -1, Down: 1, Home: -Infinity, End: Infinity };

/** The lists of the sidebar, each row a `NavItem` in an `li`. All of them are one stop for Tab, at the one that is selected; the arrows go from row to row. */
export function NavList({ children }: { children: ReactNode }) {
  const list = useRef<HTMLDivElement>(null);
  const rows = () => [...list.current!.querySelectorAll<HTMLElement>("[data-slot=nav-item]")];
  // On the elements themselves: the rows do not know of each other.
  const settle = () => {
    const all = rows(), stop = all.find((row) => row === document.activeElement) ?? all.find((row) => row.ariaCurrent) ?? all[0];
    for (const row of all) row.tabIndex = row === stop ? 0 : -1;
  };
  useLayoutEffect(settle);
  const onKeyDown = (event: KeyboardEvent) => {
    const step = Object.entries(STEPS).find(([keys]) => pressed(event, keys))?.[1], all = rows(), at = all.indexOf(event.target as HTMLElement);
    if (step === undefined || at < 0) return;
    event.preventDefault();
    all[Math.min(all.length - 1, Math.max(0, at + step))]!.focus();
  };
  return <div ref={list} onKeyDown={onKeyDown} onFocus={settle} onBlur={settle}>{children}</div>;
}
