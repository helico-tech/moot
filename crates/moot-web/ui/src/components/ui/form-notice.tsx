import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { Icon } from "./icon";

const LOOK = {
  info: "bg-brand-soft [&>svg]:text-link",
  error: "bg-danger-soft text-destructive",
  warn: "bg-warn-soft text-warn",
};

/** At the top of a form or a page: what one has to know first, or what went wrong. `now`: it is read at once, also when nothing went wrong. */
export function FormNotice({ kind = "info", now = kind === "error", className, children }: { kind?: keyof typeof LOOK; now?: boolean; className?: string; children: ReactNode }) {
  return (
    <div role={now ? "alert" : "status"} data-slot="form-notice" className={cn("flex gap-2 rounded-md px-3 py-2 text-sm forced-colors:border", LOOK[kind], className)}>
      <Icon name={kind === "info" ? "info" : "warning"} className="mt-0.5 max-sm:mt-[3px]" />
      <p className="min-w-0 text-pretty wrap-anywhere">{children}</p>
    </div>
  );
}
