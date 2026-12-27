import { Button as Base } from "@base-ui/react/button";
import { cva } from "class-variance-authority";
import { cn } from "@/lib/utils";
import { Icon, type IconName } from "./icon";
import { Spinner } from "./spinner";

const look = cva(
  "relative inline-flex shrink-0 items-center justify-center gap-1 rounded-md border border-transparent font-medium whitespace-nowrap transition-colors select-none aria-disabled:not-aria-busy:opacity-50 max-sm:h-11 max-sm:px-4",
  {
    variants: {
      variant: {
        primary: "bg-primary text-primary-foreground hover:bg-primary-hover active:bg-primary-hover",
        secondary: "border-input bg-card hover:bg-accent active:bg-pressed",
        ghost: "hover:bg-accent active:bg-pressed",
        danger: "bg-danger-fill text-primary-foreground hover:bg-danger-fill-hover active:bg-danger-fill-hover",
      },
      size: { sm: "h-7 px-2", md: "h-8 px-3", lg: "h-10 px-4" },
    },
  },
);

/**
 * A label without an icon: the button keeps its width when the spinner comes, so that nothing beside it moves. The room
 * for the spinner comes out of the padding. `sm` has too little of that: there it lies over the label.
 */
const SQUEEZED = { sm: "", md: "px-[3px] max-sm:px-[7px]", lg: "px-[7px] max-sm:px-[7px]" };

export type ButtonProps = Omit<Base.Props, "className" | "focusableWhenDisabled"> & {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md" | "lg";
  icon?: IconName;
  /** Its text can be long, and goes on in a second line where there is no room. */
  wraps?: boolean;
  /** Its work is under way: a spinner, and presses do nothing. */
  loading?: boolean;
  className?: string;
};

/** One that is off can still have the focus, so that a tooltip can say why. The one that sends a form needs `type="submit"`. */
export function Button({ variant = "secondary", size = "md", icon, wraps = false, loading = false, disabled = false, className, children, ...props }: ButtonProps) {
  const off = disabled || loading, bare = loading && !icon, over = bare && size === "sm";
  return (
    <Base
      data-slot="button"
      focusableWhenDisabled
      disabled={off}
      aria-busy={loading || undefined}
      className={cn(look({ variant, size }), bare && SQUEEZED[size], wraps && "h-auto min-h-8 py-1 whitespace-normal wrap-anywhere max-sm:h-auto max-sm:min-h-11", wraps && size === "lg" && "min-h-10", className)}
      // Base UI takes every key from one that is off, and then no shortcut works from there. Only its own two are nothing.
      render={({ onKeyDown, ...own }) => <button {...own} onKeyDown={(event) => { if (!off || event.key === "Enter" || event.key === " ") onKeyDown?.(event); }} />}
      {...props}
    >
      {icon ? (
        <span className="grid size-4 shrink-0 place-items-center max-sm:size-5">
          {loading ? <Spinner /> : <Icon name={icon} className="max-sm:size-5" />}
        </span>
      ) : loading && <Spinner className={cn(over && "absolute")} />}
      {over ? <span className="opacity-0">{children}</span> : children}
    </Base>
  );
}
