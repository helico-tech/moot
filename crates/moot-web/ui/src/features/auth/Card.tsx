import { type ReactNode, useEffect } from "react";
import logo from "@/components/logo.svg?inline";
import { Button } from "@/components/ui/button";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { cn } from "@/lib/utils";
import type { Busy } from "./press";

type Props = {
  title: string;
  /** Leave more room for a long form. */
  compact?: boolean;
  /** One line below it. */
  text?: ReactNode;
  children?: ReactNode;
};

const Frame = ({ name, children, compact }: { name: string; children: ReactNode; compact?: boolean }) => (
  <main aria-label={name} tabIndex={-1} className={cn("h-(--screen) overflow-y-auto bg-background px-6 pb-[max(24px,var(--safe-bottom))] outline-none tall-phone:scroll-pb-18 max-sm:pt-[max(24px,env(safe-area-inset-top))]", compact ? "pt-[min(20vh,128px)]" : "pt-[20vh]")}>
    <div className="mx-auto max-w-100">
      <img src={logo} alt="" className="size-10" />
      {children}
    </div>
  </main>
);

/** Every page for people who are not signed in: the mark, a title, a line, and what there is to do. */
export function Card({ title, text, children, compact }: Props) {
  useEffect(() => { document.title = title; }, [title]);
  return (
    <Frame name={title} compact={compact}>
      <h1 className="mt-4 text-hero text-balance wrap-anywhere">{title}</h1>
      {text && <p className="mt-1 text-sm text-pretty wrap-anywhere text-muted-foreground">{text}</p>}
      {children && <div className="mt-6">{children}</div>}
    </Frame>
  );
}

/** Such a page before it is known what it says: a title, a line, the fields of a new account, and what stands above its button. */
export const CardSkeleton = () => (
  <Frame name="moot">
    <Loading className="mt-4">
      <div className="flex h-7 items-center"><Skeleton shape="block" className="h-6 w-3/4" /></div>
      <div className="mt-1 flex h-5 items-center max-sm:h-[22px]"><Skeleton className="w-1/2" /></div>
      <div className="mt-6 flex flex-col gap-4">
        {[["w-16"], ["w-12", "w-40"]].map(([label, hint]) => (
          <div key={label} className="flex flex-col gap-1">
            <div className="flex h-4 items-center max-sm:h-[18px]"><Skeleton className={label} /></div>
            <Skeleton shape="block" className="h-10 max-sm:h-11" />
            {hint && <div className="flex h-4 items-center max-sm:h-[18px]"><Skeleton className={hint} /></div>}
          </div>
        ))}
        <div className="flex h-10 items-center max-sm:h-11"><Skeleton className="w-full" /></div>
        <Skeleton shape="block" className="mt-2 h-10 max-sm:h-11" />
      </div>
    </Loading>
  </Frame>
);

type SubmitProps = {
  busy?: Busy;
  disabled?: boolean;
  /** Another button. */
  beside?: ReactNode;
  /** Another one, as wide as this. */
  below?: ReactNode;
  children: ReactNode;
};

/**
 * The button of the form on such a page. On a phone that is too small for all of it the fields go past behind it, and it stays
 * at the very bottom. On a lower screen, as beside a keyboard, it would cover the field that one is at: there it goes along.
 * As the first thing of the form it has no gap of its own: the card's is there.
 */
export const Submit = ({ busy, disabled = false, beside, below, children }: SubmitProps) => (
  <div className={cn(below && "flex-col", "flex gap-2 bg-background pt-2 first:pt-0 max-sm:-mt-1 max-sm:-mb-3 max-sm:flex-col max-sm:py-3 max-sm:first:mt-0 max-sm:first:pt-0 tall-phone:sticky tall-phone:bottom-[calc(var(--safe-bottom)-24px)] tall-phone:before:pointer-events-none tall-phone:before:absolute tall-phone:before:inset-x-0 tall-phone:before:bottom-full tall-phone:before:h-2 tall-phone:before:bg-linear-to-t tall-phone:before:from-background")}>
    <Button type="submit" variant="primary" size="lg" className={below ? undefined : "sm:flex-1"} loading={busy === "server" || busy === "browser"} disabled={disabled || busy === "provider"}>{busy === "browser" ? "Look at your browser…" : children}</Button>
    {beside}{below}
  </div>
);
