import { type ReactNode, useEffect } from "react";
import { Button, type ButtonProps } from "@/components/ui/button";

type Props = {
  title: string;
  /** One line below it. */
  text?: ReactNode;
  children?: ReactNode;
};

/** Every page for people who are not signed in: the mark, a title, a line, and what there is to do. */
export function Card({ title, text, children }: Props) {
  useEffect(() => { document.title = title; }, [title]);
  return (
    <main aria-label={title} tabIndex={-1} className="h-dvh overflow-y-auto bg-background px-6 pt-[20vh] pb-6 outline-none max-sm:scroll-pb-18 max-sm:pt-[max(24px,env(safe-area-inset-top))]">
      <div className="mx-auto max-w-100">
        <img src="/favicon.svg" alt="" className="size-10" />
        <h1 className="mt-4 text-hero text-balance">{title}</h1>
        {text && <p className="mt-1 text-sm text-pretty text-muted-foreground">{text}</p>}
        {children && <div className="mt-6">{children}</div>}
      </div>
    </main>
  );
}

/** The button of the form on such a page. On a phone that is too small for all of it the fields go past below it, and it stays. */
export const Submit = (props: Pick<ButtonProps, "loading" | "disabled" | "children">) => (
  <div className="bg-background pt-2 max-sm:sticky max-sm:bottom-0 max-sm:-mt-1 max-sm:-mb-3 max-sm:py-3">
    <Button type="submit" variant="primary" size="lg" className="w-full" {...props} />
  </div>
);
