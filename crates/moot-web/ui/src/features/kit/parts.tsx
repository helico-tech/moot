import type { ReactNode } from "react";

export function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-12">
      <h2 className="mb-4 text-title">{title}</h2>
      {children}
    </section>
  );
}

/** A thing to look at, with its name and what it is for below it. */
export function Sample({ name, use, children }: { name: string; use?: string; children: ReactNode }) {
  return (
    <figure className="flex flex-col">
      {children}
      <figcaption className="mt-2 text-xs">
        <span className="font-medium">{name}</span>
        {use && <span className="block text-muted-foreground">{use}</span>}
      </figcaption>
    </figure>
  );
}
