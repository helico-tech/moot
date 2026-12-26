import { cn } from "@/lib/utils";

type Props = {
  /** The day that starts here, or what else does. */
  day?: string;
  /** What is below it is new. */
  unread?: boolean;
};

/** Above the first message of a day, and above the first new one. Where both are one it is one line: "Today · New". */
export function DayLine({ day, unread = false }: Props) {
  const label = [day, unread && "New"].filter(Boolean).join(" · ");
  return (
    <div className="px-(--gutter) pt-3 pb-1">
      <div
        role="separator"
        aria-label={label}
        className={cn("flex items-center gap-3 text-xs font-medium tabular-nums before:h-px before:flex-1 after:h-px after:flex-1", unread ? "text-link before:bg-brand after:bg-brand" : "text-muted-foreground before:bg-border after:bg-border")}
      >
        {label}
      </div>
    </div>
  );
}
