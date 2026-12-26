import { type ReactNode, useEffect } from "react";
import logo from "@/components/logo.svg?inline";
import { Button, type ButtonProps } from "@/components/ui/button";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { cn } from "@/lib/utils";

type Props = {
  title: string;
  /** One line below it. */
  text?: ReactNode;
  children?: ReactNode;
};

const Frame = ({ name, children }: { name: string; children: ReactNode }) => (
  <main aria-label={name} tabIndex={-1} className="h-dvh overflow-y-auto bg-background px-6 pt-[20vh] pb-6 outline-none tall-phone:scroll-pb-18 max-sm:pt-[max(24px,env(safe-area-inset-top))]">
    <div className="mx-auto max-w-100">
      <img src={logo} alt="" className="size-10" />
      {children}
    </div>
  </main>
);

/** Every page for people who are not signed in: the mark, a title, a line, and what there is to do. */
export function Card({ title, text, children }: Props) {
  useEffect(() => { document.title = title; }, [title]);
  return (
    <Frame name={title}>
      <h1 className="mt-4 text-hero text-balance wrap-anywhere">{title}</h1>
      {text && <p className="mt-1 text-sm text-pretty wrap-anywhere text-muted-foreground">{text}</p>}
      {children && <div className="mt-6">{children}</div>}
    </Frame>
  );
}

/** Such a page before it is known what it says: a title, a line, and the fields of a new account with their hints. */
export const CardSkeleton = () => (
  <Frame name="moot">
    <Loading className="mt-4">
      <div className="flex h-7 items-center"><Skeleton shape="block" className="h-6 w-3/4" /></div>
      <div className="mt-1 flex h-5 items-center max-sm:h-[22px]"><Skeleton className="w-1/2" /></div>
      <div className="mt-6 flex flex-col gap-4">
        {[["w-16"], ["w-12", "w-40"], ["w-14", "w-32"]].map(([label, hint]) => (
          <div key={label} className="flex flex-col gap-1">
            <div className="flex h-4 items-center max-sm:h-[18px]"><Skeleton className={label} /></div>
            <Skeleton shape="block" className="h-10 max-sm:h-11" />
            {hint && <div className="flex h-4 items-center max-sm:h-[18px]"><Skeleton className={hint} /></div>}
          </div>
        ))}
        <Skeleton shape="block" className="mt-2 h-10 max-sm:h-11" />
      </div>
    </Loading>
  </Frame>
);

/**
 * The button of the form on such a page. On a phone that is too small for all of it the fields go past behind it, and it stays
 * at the very bottom. On a lower screen, as beside a keyboard, it would cover the field that one is at: there it goes along.
 * `loose`: always, because so long a form has a field in that place on the screens of small phones too.
 */
export const Submit = ({ loose = false, ...props }: Pick<ButtonProps, "loading" | "disabled" | "children"> & { loose?: boolean }) => (
  <div className={cn("bg-background pt-2 max-sm:-mt-1 max-sm:-mb-3 max-sm:py-3", !loose && "tall-phone:sticky tall-phone:-bottom-6 tall-phone:before:pointer-events-none tall-phone:before:absolute tall-phone:before:inset-x-0 tall-phone:before:bottom-full tall-phone:before:h-2 tall-phone:before:bg-linear-to-t tall-phone:before:from-background")}>
    <Button type="submit" variant="primary" size="lg" className="w-full" {...props} />
  </div>
);
