import type { MouseEvent, ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { cn } from "@/lib/utils";
import { CountPill, said } from "./count-pill";
import { Icon } from "./icon";
import { Loading, Skeleton } from "./skeleton";

type Props = {
  title: string;
  /** Nothing is cut off: the title and the second line go on in a next line where there is no room, and the row grows with them. */
  whole?: boolean;
  /** An avatar or an icon, before the title. */
  start?: ReactNode;
  /** A `Tag` or two, after the title. Plain text there gets `self-baseline`: it stands on the line of the title. */
  tags?: ReactNode;
  /** The second line. With it the row is 56 px high. */
  text?: string;
  /** Further details below the second line, never cut off. */
  detail?: ReactNode;
  /** What is wrong with it, in the place of the second line: in red, and never cut off. The row grows with it. */
  wrong?: string;
  /** Buttons, on the right. */
  actions?: ReactNode;
  /** Where focus goes if this row is removed while it has focus. */
  focusAfterRemove?: () => HTMLElement | null;
  /** Where a press on the row goes; or what it does. */
  to?: string;
  /** The same for a page that the browser loads, such as another workspace. */
  href?: string;
  /** What is new behind it, as the sidebar says it: bold, and a pill with what is for you. */
  news?: { unread: boolean; count: number };
  /** It leads one step further into the settings, or to another workspace: a chevron says so. */
  onward?: boolean;
  onClick?: (event: MouseEvent) => void;
  /** What it opens is on its way. `start` shows it. */
  loading?: boolean;
  /** It has a hairline above it also when it is the first one: something else stands there. */
  lined?: boolean;
  className?: string;
};

/** A row of a list, in a `<ul>`. All of it but its buttons can be pressed when it goes somewhere. */
export function ListRow({ title, whole = false, start, tags, text, detail, wrong, actions, focusAfterRemove, to, href, news, onward = false, onClick, loading = false, lined = false, className }: Props) {
  const from = useLocation().pathname; // so that the arrow on a phone goes back, and not on
  const grows = wrong !== undefined || detail !== undefined || whole;
  const body = {
    className: cn("flex h-full min-w-0 flex-1 items-center gap-3 pl-2 text-left outline-none max-sm:[&>svg]:size-5", !actions && "pr-2", grows && "py-2"),
    children: (
      <>
        {start}
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            {news && <span className="sr-only">{said(title, news.unread, news.count)}</span>}
            <span aria-hidden={news && true} title={title} className={cn("self-baseline", whole ? "wrap-anywhere" : "truncate", !news ? "font-medium" : news.unread && "font-semibold")}>{title}</span>
            {tags}
          </span>
          {wrong !== undefined ? <span className="block text-xs text-pretty wrap-anywhere text-destructive">{wrong}</span> : text !== undefined && <span title={text} className={cn("block text-xs text-muted-foreground", whole ? "wrap-anywhere" : "truncate")}>{text}</span>}
          {detail !== undefined && <span className="block text-xs wrap-anywhere text-muted-foreground">{detail}</span>}
        </span>
        {news && <span aria-hidden="true" className="contents"><CountPill count={news.count} /></span>}
        {onward && <Icon name="chevron-right" className="text-muted-foreground" />}
      </>
    ),
  };
  const press = { ...body, "data-press": "", onClick, "aria-busy": loading || undefined };
  return (
    // The hairline is as wide as what is in the row, and the hover is wider. It lies over the row: a phone's are 44 px high with it.
    // With buttons a phone's row is higher: they are 44 px high themselves.
    <li
      ref={focusAfterRemove && ((row) => {
        if (!row) return;
        return () => {
          if (!row.contains(document.activeElement)) return;
          // The replacement can be mounted in the same commit, as when the last row goes.
          queueMicrotask(() => {
            if (!row.isConnected && document.activeElement === document.body) focusAfterRemove()?.focus({ preventScroll: true });
          });
        };
      })}
      className={cn("relative before:absolute before:inset-x-2 before:top-0 before:border-t before:border-border", !lined && "first:before:hidden", !grows && (text !== undefined ? "h-14" : actions ? "h-11 max-sm:h-14" : "h-11"), className)}
    >
      <div
        data-slot="list-row"
        // The row wears the ring of the part that is pressed.
        className={cn(
          "flex h-full items-center gap-3 rounded-md text-sm transition-colors has-[>[data-press]:active]:bg-pressed has-[>[data-press]:focus-visible]:focus-ring has-[>[data-press]:focus-visible]:outline-offset-0",
          grows && "min-h-14",
          (to !== undefined || href !== undefined || onClick || actions) && "hover:bg-accent", // else there is nothing to press
        )}
      >
        {to !== undefined ? <Link to={to} state={{ from }} {...press} /> : href !== undefined ? <a href={href} {...press} /> : onClick ? <button type="button" {...press} /> : <div {...body} />}
        {actions && <div className="flex shrink-0 items-center gap-1 pr-2">{actions}</div>}
      </div>
    </li>
  );
}

type SkeletonProps = {
  /** Six at most. */
  rows?: number;
  /** What the rows that come start with. */
  start?: "face" | "icon";
  className?: string;
  /** The place of what stands above the rows and comes with them. */
  children?: ReactNode;
};

/** Where a list of rows with two lines comes. */
export const ListSkeleton = ({ rows = 6, start, className, children }: SkeletonProps) => (
  <Loading className={className}>
    {children}
    {["w-24", "w-32", "w-28", "w-40", "w-24", "w-36"].slice(0, rows).map((width, i) => (
      <span key={i} className="flex h-14 items-center gap-3 px-2">
        {start && <Skeleton shape={start === "face" ? "circle" : "block"} className={cn("shrink-0", start === "face" ? "size-9" : "size-4 max-sm:size-5")} />}
        <span className="grid gap-2"><Skeleton className={width} /><Skeleton className="w-16" /></span>
      </span>
    ))}
  </Loading>
);
