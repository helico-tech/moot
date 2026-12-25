import type { MouseEvent, ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { cn } from "@/lib/utils";
import { Icon } from "./icon";
import { Loading, Skeleton } from "./skeleton";

type Props = {
  title: string;
  /** An avatar or an icon, before the title. */
  start?: ReactNode;
  /** A `Tag` or two, after the title. */
  tags?: ReactNode;
  /** The second line. With it the row is 56 px high. */
  text?: string;
  /** Buttons, on the right. */
  actions?: ReactNode;
  /** Where a press on the row goes; or what it does. */
  to?: string;
  /** It leads one step further into the settings: a chevron says so. */
  onward?: boolean;
  onClick?: (event: MouseEvent) => void;
  className?: string;
};

/** A row of a list, in a `<ul>`. All of it but its buttons can be pressed when it goes somewhere. */
export function ListRow({ title, start, tags, text, actions, to, onward = false, onClick, className }: Props) {
  const from = useLocation().pathname; // so that the arrow on a phone goes back, and not on
  const body = {
    className: cn("flex h-full min-w-0 flex-1 items-center gap-3 pl-2 text-left outline-none max-sm:[&>svg]:size-5", !actions && "pr-2"),
    children: (
      <>
        {start}
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-2">
            <span title={title} className="truncate font-medium">{title}</span>
            {tags}
          </span>
          {text !== undefined && <span title={text} className="block truncate text-xs text-muted-foreground">{text}</span>}
        </span>
        {onward && <Icon name="chevron-right" className="text-muted-foreground" />}
      </>
    ),
  };
  const press = { ...body, "data-press": "", onClick };
  return (
    // The hairline is on the `<li>`, so that it stays straight above the round corners of the row. It lies over the row: a phone's are 44 px high with it.
    // With buttons a phone's row is higher: they are 44 px high themselves.
    <li className={cn("relative not-first:before:absolute not-first:before:inset-x-0 not-first:before:top-0 not-first:before:border-t not-first:before:border-border", text !== undefined ? "h-14" : actions ? "h-11 max-sm:h-14" : "h-11", className)}>
      <div
        data-slot="list-row"
        // The row wears the ring of the part that is pressed.
        className={cn(
          "flex h-full items-center gap-3 rounded-md text-sm transition-colors has-[>[data-press]:active]:bg-pressed has-[>[data-press]:focus-visible]:focus-ring has-[>[data-press]:focus-visible]:outline-offset-0",
          (to !== undefined || onClick || actions) && "hover:bg-accent", // else there is nothing to press
        )}
      >
        {to !== undefined ? <Link to={to} state={{ from }} {...press} /> : onClick ? <button type="button" {...press} /> : <div {...body} />}
        {actions && <div className="flex shrink-0 items-center gap-1 pr-2">{actions}</div>}
      </div>
    </li>
  );
}

/** Where a list of rows with a face and two lines comes. */
export const ListSkeleton = ({ rows = 6, className }: { rows?: number; className?: string }) => (
  <Loading className={className}>
    {["w-24", "w-32", "w-28", "w-40", "w-24", "w-36"].slice(0, rows).map((width, i) => (
      <span key={i} className="flex h-14 items-center gap-3 px-2">
        <Skeleton shape="circle" className="size-9 shrink-0" />
        <span className="grid gap-2"><Skeleton className={width} /><Skeleton className="w-16" /></span>
      </span>
    ))}
  </Loading>
);
