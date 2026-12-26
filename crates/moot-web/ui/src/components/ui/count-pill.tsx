import { count as short } from "@/lib/format";
import { cn } from "@/lib/utils";

/** What a row says of what is new behind it: "website, 1 new for you", "deploys, unread". */
export const said = (name: string, unread: boolean, count: number) => [name, count > 0 ? `${count} new for you` : unread && "unread"].filter(Boolean).join(", ");

/** A name with its pill at the end of the row. What one sees is hidden from who hears it, or the count would run into the name. */
export const News = ({ name, unread, count }: { name: string; unread: boolean; count: number }) => {
  const text = said(name, unread, count), more = text !== name;
  return (
    <>
      {more && <span className="sr-only">{text}</span>}
      <span aria-hidden={more || undefined} title={name} className="min-w-0 flex-1 truncate">{name}</span>
      <span aria-hidden="true" className="contents"><CountPill count={count} /></span>
    </>
  );
};

/** How many messages are for you; nothing when there are none. What it stands in says it in words. */
export function CountPill({ count, className }: { count: number; className?: string }) {
  if (count < 1) return null;
  return (
    <span
      data-slot="count-pill"
      className={cn("inline-grid h-4.5 min-w-4.5 shrink-0 place-items-center rounded-full bg-primary px-1 text-tag font-semibold text-primary-foreground tabular-nums forced-colors:border", className)}
    >
      {short(count)}
    </span>
  );
}
