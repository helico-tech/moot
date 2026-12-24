import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/** The name of a group in the sidebar. `action` is an `IconButton` of size `sm`. */
export function SectionLabel({ action, className, children }: { action?: ReactNode; className?: string; children: ReactNode }) {
  return (
    <div data-slot="section-label" className={cn("mt-2 flex h-7 items-center justify-between gap-2 pl-2 max-sm:h-11", className)}>
      <h2 className="truncate text-xs font-medium text-faint">{children}</h2>
      {/* On a phone the button is wider than its icon: this keeps the icon above the counts of the rows. */}
      {action && <div className="shrink-0 max-sm:-mr-[7px]">{action}</div>}
    </div>
  );
}
