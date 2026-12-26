import { type ReactNode, useState } from "react";
import { Layer } from "@/components/ui/layer";
import { cn } from "@/lib/utils";

export function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-12">
      <h2 className="mb-4 text-title">{title}</h2>
      {children}
    </section>
  );
}

export const Row = ({ className, children }: { className?: string; children: ReactNode }) => <ul className={cn("mb-6 flex flex-wrap gap-x-6 gap-y-4", className)}>{children}</ul>;
export const Grid = ({ children }: { children: ReactNode }) => <ul className="grid gap-x-8 gap-y-6 sm:grid-cols-3 lg:grid-cols-4">{children}</ul>;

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

type State = "hover" | "active" | "focus";
export const STATES: [string, State?][] = [["At rest"], ["Hover", "hover"], ["Pressed", "active"], ["Focus", "focus"]];

/** A control in one of its states, with the name of the state. `look` draws it as if the mouse or the focus were there. Of a group only the one that Tab goes to has the ring, and of a password the field and not its eye. */
export function Shown({ state, look, children }: { state: string; look?: State; children: ReactNode }) {
  return (
    <li className="min-w-0">
      <div
        data-look={look}
        className="data-[look=focus]:[&_:is([data-slot=button],[data-slot=icon-button]:not([data-slot=password-input]_*),[data-slot=input],[data-slot=password-input],[data-slot=textarea],[data-slot=select],[data-slot=nav-item],[role=checkbox],[role=radio]:not([tabindex='-1']),[role=switch])]:focus-ring data-[look=active]:[&_[data-slot=list-row]]:bg-pressed data-[look=focus]:[&_[data-slot=list-row]]:focus-ring data-[look=focus]:[&_:is([data-slot=segmented]_[role=radio],[data-slot=nav-item],[data-slot=list-row])]:outline-offset-0"
      >
        {children}
      </div>
      <p className="mt-3 text-tag text-faint">{state}</p>
    </li>
  );
}

/** A place in which something is open, beside others: what opens in it stays in it, also what is a sheet at the bottom of a phone's screen. */
export function Stage({ className, children }: { className?: string; children: ReactNode }) {
  const [box, setBox] = useState<HTMLElement | null>(null);
  return (
    <div className={cn("relative contain-layout max-sm:overflow-clip max-sm:rounded-lg max-sm:border max-sm:p-4", className)}>
      <Layer value={box}>{children}</Layer>
      <div ref={setBox} />
    </div>
  );
}
