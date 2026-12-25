import { count as short } from "@/lib/format";
import { cn } from "@/lib/utils";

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
