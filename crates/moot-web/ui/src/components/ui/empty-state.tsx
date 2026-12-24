import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { Icon, type IconName } from "./icon";

type Props = {
  icon: IconName;
  title: string;
  /** One sentence. */
  text?: ReactNode;
  /** One button at most. */
  action?: ReactNode;
  /** In a list or a card, and not alone on its page. */
  inline?: boolean;
  className?: string;
};

/** What stands where nothing is: why, and what to do. In the middle of its area. */
export function EmptyState({ icon, title, text, action, inline = false, className }: Props) {
  return (
    <div data-slot="empty-state" className={cn("flex flex-col items-center justify-center px-6 text-center", inline ? "py-8" : "min-h-full py-12", className)}>
      <Icon name={icon} size={24} className="text-faint" />
      <h2 className={cn("text-balance", inline ? "mt-2 text-sm font-medium" : "mt-3 text-title")}>{title}</h2>
      {text && <p className="mt-1 max-w-100 text-sm text-balance text-muted-foreground">{text}</p>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}
