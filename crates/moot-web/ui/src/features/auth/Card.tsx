import { type ReactNode, useEffect } from "react";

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
    <main aria-label={title} tabIndex={-1} className="h-dvh overflow-y-auto bg-background px-6 pt-[20vh] pb-6 outline-none max-sm:pt-[max(24px,env(safe-area-inset-top))]">
      <div className="mx-auto max-w-100">
        <img src="/favicon.svg" alt="" className="size-10" />
        <h1 className="mt-4 text-hero text-balance">{title}</h1>
        {text && <p className="mt-1 text-sm text-pretty text-muted-foreground">{text}</p>}
        {children && <div className="mt-6">{children}</div>}
      </div>
    </main>
  );
}
