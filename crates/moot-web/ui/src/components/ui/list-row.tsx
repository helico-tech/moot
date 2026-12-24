import type { ReactNode } from "react";
import { Link } from "react-router";
import { cn } from "@/lib/utils";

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
  onClick?: () => void;
  className?: string;
};

/** A row of a list, in a `<ul>`. All of it but its buttons can be pressed when it goes somewhere. */
export function ListRow({ title, start, tags, text, actions, to, onClick, className }: Props) {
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
      </>
    ),
  };
  const press = { ...body, "data-press": "", onClick };
  return (
    // The hairline is on the `<li>`, so that it stays straight above the round corners of the row.
    // With buttons a phone's row is higher: they are 44 px high themselves.
    <li className={cn("not-first:border-t", text !== undefined ? "h-14" : actions ? "h-11 max-sm:h-14" : "h-11", className)}>
      <div
        data-slot="list-row"
        // The row wears the ring of the part that is pressed.
        className="flex h-full items-center gap-3 rounded-md text-sm transition-colors hover:bg-accent has-[>[data-press]:active]:bg-pressed has-[>[data-press]:focus-visible]:focus-ring has-[>[data-press]:focus-visible]:outline-offset-0"
      >
        {to !== undefined ? <Link to={to} {...press} /> : onClick ? <button type="button" {...press} /> : <div {...body} />}
        {actions && <div className="flex shrink-0 items-center gap-1 pr-2">{actions}</div>}
      </div>
    </li>
  );
}
