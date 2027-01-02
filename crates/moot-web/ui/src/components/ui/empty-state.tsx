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
  /** `h1` where the page has no other title. */
  as?: "h1" | "h2";
  /** In a list or a card, and not alone on its page. */
  inline?: boolean;
  className?: string;
};

/** When its button goes with it, because there is something now, the page has the focus, and not nobody. */
const passOn = (el: HTMLElement | null) => () => {
  if (!el?.contains(document.activeElement)) return;
  queueMicrotask(() => { if (document.activeElement === document.body) document.querySelector("main")?.focus({ preventScroll: true }); });
};

/** What stands where nothing is: why, and what to do. In the middle of its area. */
export function EmptyState({ icon, title, text, action, as: Title = "h2", inline = false, className }: Props) {
  return (
    <div ref={passOn} data-slot="empty-state" className={cn("flex flex-col items-center justify-center px-6 text-center", inline ? "py-8" : "min-h-full py-12", className)}>
      <Icon name={icon} size={24} className="text-faint" />
      <Title className={cn("max-w-full text-balance wrap-anywhere", inline ? "mt-2 text-sm font-medium" : "mt-3 text-title")}>{title}</Title>
      {text && <p className="mt-1 max-w-100 text-sm text-balance text-muted-foreground">{text}</p>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}
