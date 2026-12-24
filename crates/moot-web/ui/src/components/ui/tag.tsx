import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/** One word about a person or a channel: Bot, Admin, Owner, Private, Archived, Deactivated. A line and no ground, so that it shows on a row under the mouse too. */
export function Tag({ className, children }: { className?: string; children: ReactNode }) {
  return (
    <span data-slot="tag" className={cn("inline-flex h-4.5 shrink-0 items-center rounded-sm border border-input px-1 text-tag text-muted-foreground", className)}>
      {children}
    </span>
  );
}
