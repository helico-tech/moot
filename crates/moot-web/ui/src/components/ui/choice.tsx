import { type ReactNode, useId } from "react";
import { cn } from "@/lib/utils";

/** How a check box, a radio and a switch show the mouse: the grey of a hover lies around them, wherever on the label it is. */
export const halo = "transition group-hover:ring-4 group-hover:ring-accent group-active:ring-4 group-active:ring-pressed";

type Props = {
  label: string;
  hint?: string;
  /** As far in as the label starts: the hint starts there too. */
  indent: string;
  className?: string;
  /** Draws the control with these on it. Without the name of its own it would take that of the `Field` around them all. */
  children: (names: { "aria-label": string; "aria-describedby"?: string }) => ReactNode;
};

/** The label of a check box, a radio or a switch, with the control in it: all of it can be pressed. */
export function Choice({ label, hint, indent, className, children }: Props) {
  const id = useId();
  return (
    <div className={className}>
      <label className="group flex min-h-6 w-fit items-center gap-2 text-sm has-[>[aria-disabled=true]]:opacity-50 max-sm:min-h-11 max-sm:gap-3 max-sm:py-2.5">
        {children({ "aria-label": label, "aria-describedby": hint && id })}
        {label}
      </label>
      {/* On a phone the hint lies over the foot of the 44 px label, or it would hang halfway to the next choice. A press there is still for the label. */}
      {hint && <p id={id} className={cn("text-xs text-faint max-sm:pointer-events-none max-sm:-mt-2", indent)}>{hint}</p>}
    </div>
  );
}
