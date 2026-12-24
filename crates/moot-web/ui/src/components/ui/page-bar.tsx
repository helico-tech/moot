import { cn } from "@/lib/utils";
import { Button } from "./button";
import { Icon } from "./icon";
import { Spinner } from "./spinner";

type Props = {
  kind?: "warn" | "info";
  /** moot is working on it: a spinner in place of the icon. */
  busy?: boolean;
  action?: { label: string; run: () => void };
  className?: string;
  children: string;
};

/** Across the top of the main area: the connection is lost, or there is a new version. */
export function PageBar({ kind = "info", busy = false, action, className, children }: Props) {
  return (
    <div
      role="status"
      data-slot="page-bar"
      className={cn("flex h-9 items-center justify-center gap-2 px-(--gutter) text-sm max-sm:text-xs forced-colors:border-b", kind === "warn" ? "bg-warn-soft text-warn" : "bg-brand-soft [&>svg]:text-link", className)}
    >
      {busy ? <Spinner /> : <Icon name={kind === "warn" ? "warning" : "info"} />}
      <span title={children} className="truncate">{children}</span>
      {action && <Button variant="ghost" size="sm" onClick={action.run} className={cn("-my-1 max-sm:px-2", kind === "warn" ? "text-foreground" : "text-link")}>{action.label}</Button>}
    </div>
  );
}
