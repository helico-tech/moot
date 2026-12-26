import { cn } from "@/lib/utils";
import { Button, type ButtonProps } from "./button";
import { CountPill } from "./count-pill";
import type { IconName } from "./icon";
import { Tooltip } from "./tooltip";

type Props = Omit<ButtonProps, "variant" | "size" | "children"> & {
  icon: IconName;
  /** Its name, also for screen readers, and its tooltip. */
  label: string;
  /** The shortcut that does the same, for the tooltip: `Mod+K`. */
  keys?: string;
  /** Messages for you, where it leads: a pill beside the icon. */
  count?: number;
  variant?: "ghost" | "outline" | "primary";
  size?: "sm" | "md";
};

/** A button that is only an icon: 28 px, 32 px, and 44 px on a phone. */
export function IconButton({ label, keys, count = 0, variant = "ghost", size = "md", className, ...props }: Props) {
  return (
    <Tooltip text={label} keys={keys}>
      <Button
        data-slot="icon-button"
        aria-label={count > 0 ? `${label}, ${count} new for you` : label}
        variant={variant === "outline" ? "secondary" : variant}
        size={size}
        // On a phone its 44 px go up to the edge of the screen, which would cut off a ring around them. `!`: the kit draws the same.
        className={cn("aspect-square px-0 max-sm:px-0", count > 0 && "aspect-auto", variant !== "primary" && "text-muted-foreground", variant === "ghost" && "max-sm:-outline-offset-2!", className)}
        {...props}
      >
        {count > 0 && <CountPill count={count} />}
      </Button>
    </Tooltip>
  );
}
